//! Turning the cloud on and off, for the voice and for thinking, and the key
//! that both need.
//!
//! The voice on this computer is the default. The other one belongs to a
//! company: it hears the words it says and sends the user a bill. So turning
//! it on is always the user's own doing, says plainly what leaves, and is as
//! easy to turn back. What comes from the user's own things stays with the
//! voice here until the user says otherwise.

use super::engine::{Assistant, OnProgress, Pending, Session};
use super::everyday::together;
use super::gate::Refused;
use super::intent::Intent;
use super::reply::{Progress, Reply};
use crate::core::ai_router::{LlmChatMessage, LlmError, LlmRequest};
use crate::core::desktop::{apps, Level};
use crate::core::keys::{self, Secret};
use crate::core::paths;
use crate::core::settings::{AiMode, CloudSettings, Settings, CARE};
use crate::core::tts::loudness::STEP;
use crate::core::tts::openai_backend::{CloudVoice, Trouble, DEFAULT_VOICE, VOICES};

/// Where someone makes a key.
const KEY_PAGE: &str = "https://platform.openai.com/api-keys";
const BILLING_PAGE: &str = "https://platform.openai.com/settings/organization/billing";
const KEY_BOX: &str = "Paste your OpenAI key here";
const FIRST_WORDS: &str = "There. This is me with the cloud voice.";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum VoiceWish {
    Cloud,
    /// The voice on this computer.
    Here,
    /// Whether the cloud voice says everything, or only what isn't private.
    Everything(bool),
    /// One of the voices by name.
    Named(String),
    /// How loud he talks, apart from the computer's own volume.
    Loud(Level),
    HowLoud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum KeyWish {
    Give,
    Remove,
    IsThereOne,
    WhereFrom,
    AddMoney,
}

/// What the key is wanted for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyFor {
    Voice,
    Model(AiMode),
    /// They only want to hand it over. What for comes after.
    Later,
}

/// "Louder", and nothing else. Right after he spoke it is about his voice.
pub(super) fn only_louder(text: &str) -> Option<Level> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let around = &[
        "a", "bit", "little", "much", "please", "ok", "okay", "it's", "that's", "that", "was",
        "it", "is", "still", "too", "way", "make", "even", "again", "paco", "hey",
    ];
    let up = &["louder"];
    let down = &["quieter", "softer"];
    let level = &["loud", "quiet", "soft"];
    let fits = words.iter().all(|w| {
        [&around[..], up, down, level]
            .iter()
            .any(|list| list.contains(w))
    });
    if !fits || words.len() > 6 {
        return None;
    }
    if has(up) || has(&["too"]) && has(&["quiet", "soft"]) {
        return Some(Level::Up);
    }
    (has(down) || has(&["too"]) && has(&["loud"])).then_some(Level::Down)
}

/// "Talk louder", "speak a bit softer", "voice at 70", "I can't hear you".
/// It has to be about his voice: the computer's volume is something else.
fn loudness_wish(words: &[&str]) -> Option<VoiceWish> {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let next = |first: &[&str], second: &[&str]| {
        words
            .windows(2)
            .any(|two| first.contains(&two[0]) && second.contains(&two[1]))
    };
    let not_his = &[
        "microphone",
        "mic",
        "about",
        "out",
        "music",
        "song",
        "system",
        "cloud",
        "call",
        "she",
        "he",
        "they",
    ];
    if words.len() > 12 || has(not_his) {
        return None;
    }
    let voice = has(&["voice"]) || (has(&["paco", "paco's"]) && has(&["volume"]));
    let talks = has(&["talk", "speak", "talking", "speaking", "whisper", "shout"]);
    let you = has(&["you", "you're", "your", "youre", "ur"]);
    let hears = has(&["hear", "understand"])
        && next(&["hear", "understand"], &["you", "your"])
        && has(&[
            "can't", "cant", "cannot", "barely", "hardly", "not", "don't",
        ]);
    let low_words = &[
        "softer", "quieter", "softly", "quietly", "lower", "down", "less", "whisper",
    ];
    let up_words = &["louder", "loudly", "up", "raise", "higher", "more", "shout"];
    let loud = has(&["loud"]);
    let soft = has(&["quiet", "soft", "low"]);
    if !(voice
        || talks
        || hears
        || (you && (loud || soft || has(&["louder", "quieter", "softer"]))))
    {
        return None;
    }
    let of_volume = loud || has(&["volume", "level"]);
    if matches!(words.first(), Some(&("how" | "what" | "what's" | "whats"))) {
        return ((voice || you) && of_volume && !has(&["set", "change", "turn", "make"]))
            .then_some(VoiceWish::HowLoud);
    }
    let number = words
        .iter()
        .find_map(|w| w.trim_end_matches('%').parse::<u8>().ok())
        .filter(|n| *n <= 100);
    let set = |to| Some(VoiceWish::Loud(to));
    if let Some(number) = number {
        return (voice || talks).then_some(VoiceWish::Loud(Level::Set(number)));
    }
    let level_words = voice || talks || you;
    if voice && has(&["max", "maximum", "full", "loudest"]) {
        return set(Level::Set(100));
    }
    if voice && has(&["normal", "usual", "default"]) && of_volume {
        return set(Level::Set(crate::core::tts::loudness::USUAL));
    }
    let opposite = has(&["not", "don't", "dont", "less"]);
    // "You're too quiet" is a wish for more, "too loud" for less.
    if (loud || soft) && has(&["too", "so", "very", "really", "bit"]) && level_words {
        return set(if loud { Level::Down } else { Level::Up });
    }
    if hears {
        return set(Level::Up);
    }
    if loud && !opposite {
        return set(Level::Up);
    }
    if soft && (voice || talks) && !opposite {
        return set(Level::Down);
    }
    // "Speak up" is for the voice, "up" alone could be anything.
    let up = has(up_words) || (loud && opposite && !talks);
    match (up, has(low_words)) {
        (true, false) => set(Level::Up),
        (false, true) => set(Level::Down),
        _ => None,
    }
}

/// "I want to change to cloud for voice", in whatever words.
pub fn voice_wish(text: &str) -> Option<VoiceWish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    if let Some(wish) = loudness_wish(&words) {
        return Some(wish);
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let voice = &[
        "voice", "voices", "speech", "talking", "speaking", "tts", "speak", "talk",
    ];
    if !has(voice) || words.len() > 14 {
        return None;
    }
    // A question about it is for the canon.
    let asks = &[
        "how", "what", "what's", "why", "who", "which", "does", "is", "are", "when",
    ];
    if words.first().is_some_and(|w| asks.contains(w)) {
        return None;
    }
    let turns_off = has(&[
        "off", "stop", "disable", "don't", "without", "no", "quit", "not",
    ]);
    if has(&["cloud", "openai", "online"]) {
        if has(&["everything", "all"]) {
            return Some(VoiceWish::Everything(!turns_off));
        }
        if low.contains("keep my things") {
            return Some(VoiceWish::Everything(false));
        }
        return Some(match turns_off || low.contains("from cloud to local") {
            true => VoiceWish::Here,
            false => VoiceWish::Cloud,
        });
    }
    let wants = &[
        "use", "switch", "change", "go", "back", "want", "set", "give", "try", "make", "turn",
    ];
    if has(&["local", "offline", "robot", "robo", "computer's"]) && (has(wants) || words.len() <= 3)
    {
        return Some(VoiceWish::Here);
    }
    if !has(wants) {
        return None;
    }
    VOICES
        .iter()
        .find(|name| words.contains(name))
        .map(|name| VoiceWish::Named(name.to_string()))
}

/// "Ask the cloud why the sky is blue", "think in the cloud from now on",
/// "only use the cloud when you're stuck", in whatever words.
pub(super) fn cloud_wish(text: &str) -> Option<Intent> {
    let text = text.trim().trim_end_matches(['.', '!']);
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let cloud = &["cloud", "openai", "chatgpt"];
    // Files in a cloud are something else, and a question is for the canon.
    let other = &[
        "voice", "file", "files", "folder", "photos", "backup", "drive", "upload", "sync", "key",
        "storage", "open", "website", "site", "install", "download", "sent", "send",
    ];
    let asks = &[
        "how", "what's", "why", "who", "which", "does", "is", "are", "when", "where",
    ];
    if !has(cloud) || has(other) || words.first().is_some_and(|w| asks.contains(w)) {
        return None;
    }
    // "Ask the cloud" and what follows it, in their own spelling.
    let start = ["please ", "can you ", "could you ", "just ", "now "]
        .iter()
        .find_map(|polite| low.strip_prefix(polite))
        .unwrap_or(&low);
    for verb in ["ask the cloud", "ask cloud", "ask chatgpt", "ask openai"] {
        let Some(rest) = start.strip_prefix(verb) else {
            continue;
        };
        if rest.starts_with(char::is_alphanumeric) || low.len() != text.len() {
            return None;
        }
        let rest = &text[text.len() - rest.len()..];
        let rest = rest.trim_start_matches([':', ',', ' ']);
        let again = [
            "",
            "that",
            "it",
            "again",
            "about it",
            "about that",
            "this",
            "instead",
        ];
        return Some(Intent::AskCloud(
            (!again.contains(&rest.to_lowercase().as_str())).then(|| rest.to_string()),
        ));
    }
    if words.len() > 14 {
        return None;
    }
    let one =
        low.starts_with("what does the cloud say") || low.starts_with("try that in the cloud");
    if one {
        return Some(Intent::AskCloud(None));
    }
    if words.first() == Some(&"what") {
        return None;
    }
    if has(&["stuck", "needed", "necessary"])
        || low.contains("you can't")
        || low.contains("need it")
    {
        return Some(Intent::SetMode(AiMode::Auto));
    }
    let off = &[
        "off", "stop", "disable", "don't", "without", "no", "not", "never", "leave",
    ];
    if has(off) {
        return Some(Intent::SetMode(AiMode::Local));
    }
    let wants = &[
        "use", "switch", "think", "thinking", "turn", "enable", "change", "go",
    ];
    has(wants).then_some(Intent::SetMode(AiMode::Cloud))
}

/// "Change my key", "remove my OpenAI key", "where do I get a key?"
pub fn key_wish(text: &str) -> Option<KeyWish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if low == "open the openai billing page" {
        return Some(KeyWish::AddMoney);
    }
    // Keys are also on the keyboard, on a ring and in SSH.
    let kind = has(&["openai", "api", "cloud"]);
    let named = low.contains("my key") || low.contains("the key") || low.contains("a key");
    let other = has(&[
        "ssh", "press", "gpg", "car", "house", "door", "spare", "shortcut", "board",
    ]);
    if !has(&["key", "keys"]) || other || !(kind || named) || words.len() > 12 {
        return None;
    }
    if has(&["where", "how"]) && has(&["get", "find", "make", "one", "buy", "create"]) {
        return kind
            .then_some(KeyWish::WhereFrom)
            .or(named.then_some(KeyWish::WhereFrom));
    }
    if !kind && !matches!(words.last(), Some(&"key" | &"keys" | &"please")) {
        return None;
    }
    if has(&["remove", "delete", "forget", "clear", "erase"]) {
        return Some(KeyWish::Remove);
    }
    if has(&[
        "change", "replace", "enter", "add", "paste", "update", "set", "new", "give", "put",
    ]) {
        return Some(KeyWish::Give);
    }
    (kind && has(&["have", "stored", "saved"])).then_some(KeyWish::IsThereOne)
}

impl Assistant {
    /// The cloud voice, when it is on and there is a key.
    pub(super) fn cloud_voice(&self) -> Option<CloudVoice> {
        // The words of a private chat stay on this computer.
        if self.is_private() {
            return None;
        }
        let voice = &self.settings.voice;
        let key = voice.cloud.then(keys::cloud_key).flatten()?;
        Some(self.voice_with(key))
    }

    fn voice_with(&self, key: String) -> CloudVoice {
        let mut voice = CloudVoice::new(key, &self.settings.voice.cloud_voice);
        if let Some(endpoint) = &self.parts.voice_endpoint {
            voice.endpoint.clone_from(endpoint);
        }
        voice
    }

    pub(super) fn change_voice(
        &mut self,
        session: &mut Session,
        wish: VoiceWish,
        progress: OnProgress,
    ) -> Reply {
        match wish {
            VoiceWish::Cloud => match keys::cloud_key() {
                Some(key) => self.start_cloud_voice(session, &Secret::new(key), progress),
                None => ask_for_key(session, KeyFor::Voice),
            },
            VoiceWish::Here => {
                let was_on = self.settings.voice.cloud;
                let reply = self.set_voice(
                    |v| {
                        v.cloud = false;
                        v.speak = true;
                    },
                    if was_on {
                        "Back to the voice on this computer. What I say stays here."
                    } else {
                        "That's the voice I use: the one on this computer."
                    },
                );
                match was_on && keys::cloud_key().is_some() {
                    true => reply.choice("Remove my key too", "remove my openai key"),
                    false => reply,
                }
            }
            VoiceWish::Everything(all) => self.set_voice(
                |v| v.cloud_says_everything = all,
                if all {
                    "Everything I say out loud goes to OpenAI now, also what comes from your \
                     files, lists and chats. \"Keep my things off the cloud voice\" turns that back."
                } else {
                    "What comes from your files, lists and chats I say with the voice on this \
                     computer. The rest goes to OpenAI."
                },
            ),
            VoiceWish::Loud(to) => self.how_loud_he_talks(to),
            VoiceWish::HowLoud => {
                let at = self.settings.voice.volume;
                Reply::say(format!(
                    "My voice is at {at}%. 70% is about as loud as music, and the computer's own \
                     volume goes on top."
                ))
                .choice("Louder", "talk louder")
                .choice("Softer", "talk softer")
            }
            VoiceWish::Named(name) => {
                let reply = self.set_voice(|v| v.cloud_voice.clone_from(&name), "");
                if !reply.ok {
                    return reply;
                }
                if !self.settings.voice.cloud {
                    return Reply::say(format!("I'll use {name} when the cloud voice is on."))
                        .choice("Turn it on", "use the cloud voice");
                }
                Reply::say(format!("This is {name}.")).for_anyone()
            }
        }
    }

    /// His own volume. While he talks the change is heard at once.
    fn how_loud_he_talks(&mut self, to: Level) -> Reply {
        let was = self.settings.voice.volume;
        let now = match to {
            Level::Up => was.saturating_add(STEP).min(100),
            Level::Down => was.saturating_sub(STEP),
            Level::Set(percent) => percent.min(100),
        };
        if was == now && to == Level::Up {
            return Reply::say(
                "That's as loud as my voice goes. The computer's own volume can still go up.",
            )
            .choice("Turn the computer up", "turn the volume up");
        }
        let said = match (to, now) {
            (_, 0) => "My voice is at 0% now, so you won't hear it.".to_string(),
            (Level::Up, _) => format!("Louder. My voice is at {now}% now."),
            (Level::Down, _) => format!("Softer. My voice is at {now}% now."),
            (Level::Set(_), _) => format!("My voice is at {now}% now."),
        };
        self.speaker.set_volume(now);
        let reply = self.set_voice(|v| v.volume = now, &said).for_anyone();
        if self.settings.voice.speak {
            return reply;
        }
        reply.choice("Speak out loud", "speak out loud")
    }

    pub(super) fn about_key(&mut self, session: &mut Session, wish: KeyWish) -> Reply {
        match wish {
            KeyWish::Give => ask_for_key(session, self.what_the_key_is_for()),
            KeyWish::WhereFrom => {
                // The box stays open while the user is on that page.
                let waiting = session.pending.is_none();
                let opened = self.visit(KEY_PAGE);
                let words = if opened {
                    "That's the page where OpenAI makes keys. Sign in, press Create new secret \
                     key, copy it, and paste it here."
                } else {
                    "OpenAI makes keys at platform.openai.com, under API keys. Copy a new one \
                     and paste it here."
                };
                if waiting {
                    session.pending = Some(Pending::Key(self.what_the_key_is_for()));
                }
                key_box(words)
            }
            KeyWish::AddMoney => match self.visit(BILLING_PAGE) {
                true => Reply::say("That's your billing page at OpenAI. Then try me again.")
                    .choice("Try the voice", "use the cloud voice")
                    .choice("Try the cloud model", "use the cloud"),
                false => Reply::sorry(
                    "I couldn't open a browser. It's under Billing at platform.openai.com.",
                ),
            },
            KeyWish::IsThereOne => match keys::cloud_key() {
                Some(_) => {
                    Reply::say("Yes, there's a key for OpenAI on this computer. I don't show it.")
                        .choice("Replace it", "change my openai key")
                        .choice("Remove it", "remove my openai key")
                }
                None => Reply::say("No, I have no key for OpenAI."),
            },
            KeyWish::Remove => {
                if let Err(e) = keys::remove() {
                    return Reply::sorry(e);
                }
                self.settings.voice.cloud = false;
                self.settings.voice.cloud_says_everything = false;
                self.settings.ai.mode = AiMode::Local;
                self.brain.mode = AiMode::Local;
                self.brain.cloud = None;
                match self.settings.save() {
                    Ok(()) => Reply::say(
                        "Your key is gone from this computer, and nothing goes to the cloud any \
                         more. At OpenAI it still works until you delete it there.",
                    ),
                    Err(e) => Reply::sorry(format!("The key is gone. {e}.")),
                }
            }
        }
    }

    /// Open a page of ours in the browser. `false` when that didn't work.
    fn visit(&self, page: &str) -> bool {
        self.run_quietly(&apps::open_command(page)).success()
    }

    /// What was typed into the hidden box.
    pub fn take_secret(
        &mut self,
        session: &mut Session,
        secret: &Secret,
        progress: OnProgress,
    ) -> Reply {
        let what_for = match session.pending.take() {
            Some(Pending::Key(what_for)) => what_for,
            // Pasted into the chat without being asked.
            _ => self.what_the_key_is_for(),
        };
        if !keys::is_a_key(secret.reveal()) {
            session.pending = Some(Pending::Key(what_for));
            return key_box(
                "That doesn't look like a key from OpenAI. Those start with sk- and are long. \
                 Paste it again.",
            );
        }
        match what_for {
            KeyFor::Voice => self.start_cloud_voice(session, secret, progress),
            KeyFor::Model(_) | KeyFor::Later => {
                self.start_cloud_model(session, what_for, secret, progress)
            }
        }
    }

    /// Everything that can read, keep or send something, and how it is set.
    pub(super) fn how_private(&self) -> Reply {
        let open = self.settings.opened_up();
        let closed: Vec<String> = CARE
            .iter()
            .filter(|care| !open.iter().any(|o| o.key == care.key))
            .map(|care| care.about.to_string())
            .collect();
        let mut text = match open.as_slice() {
            [] => "As private as it gets. ".to_string(),
            [one] => format!("One thing is on: {}. ", one.about),
            some => {
                let on: Vec<String> = some.iter().map(|care| care.about.to_string()).collect();
                format!("{} things are on: {}. ", some.len(), together(&on))
            }
        };
        text.push_str(&format!(
            "Off: {}. Our chats stay on this computer until you delete them.",
            together(&closed)
        ));
        let mut offered: Vec<&str> = Vec::new();
        let mut reply = Reply::say(text).for_anyone();
        for care in open {
            if !offered.contains(&care.say) && offered.len() < 3 {
                offered.push(care.say);
                let label = care.say[..1].to_uppercase() + &care.say[1..];
                reply = reply.choice(label, care.say);
            }
        }
        reply.choice("What was sent", "what was sent")
    }

    /// What uses a key at the moment.
    fn what_the_key_is_for(&self) -> KeyFor {
        match self.settings.ai.mode {
            _ if self.settings.voice.cloud => KeyFor::Voice,
            AiMode::Local => KeyFor::Later,
            mode => KeyFor::Model(mode),
        }
    }

    /// Ask the model something short with the key. That checks the key and
    /// the balance at once.
    pub(super) fn start_cloud_model(
        &mut self,
        session: &mut Session,
        what_for: KeyFor,
        key: &Secret,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing("Trying the key".into()));
        let mut settings = self.settings.clone();
        if settings.cloud.model.is_empty() {
            settings.cloud.model = CloudSettings::USUAL_MODEL.to_string();
        }
        let known = key.reveal().trim().to_string();
        let had_it = keys::cloud_key().as_deref() == Some(known.as_str());
        let Some(cloud) = (self.parts.cloud_from)(&settings.cloud, Some(known)) else {
            return Reply::sorry("The address of the cloud in the settings file isn't right.")
                .details(paths::friendly(&Settings::path()));
        };
        let hello = LlmRequest {
            messages: Some(vec![LlmChatMessage::new("user", "Say only: ready.")]),
            quick: true,
            ..LlmRequest::default()
        };
        let tried = self.parts.gate.send(&cloud, hello, &[], false, &mut |_| {});
        let trouble = match tried {
            Ok(_) => {
                if let Err(e) = keys::keep(key) {
                    return Reply::sorry(e);
                }
                self.brain.cloud = Some(cloud);
                self.settings.cloud.model = settings.cloud.model;
                let KeyFor::Model(mode) = what_for else {
                    if let Err(e) = self.settings.save() {
                        self.log("WARN", &e);
                    }
                    return Reply::say(
                        "The key works, and it stays on this computer. Nothing uses it yet. \
                         What is it for?",
                    )
                    .choice("Thinking", "use the cloud")
                    .choice("Your voice", "use the cloud voice");
                };
                return self.now_in(mode);
            }
            Err(Refused::Failed(LlmError::Service(trouble))) => trouble,
            Err(Refused::Failed(LlmError::Transport(_) | LlmError::Timeout(_))) => {
                Trouble::Unreachable
            }
            Err(Refused::Failed(e)) => Trouble::Other(e.to_string()),
            Err(Refused::NeedsConsent(_)) => Trouble::Other("it needs a yes first".into()),
        };
        match trouble {
            Trouble::NoBalance => {
                // The key is good, so nobody has to paste it twice.
                let kept = keys::keep(key).is_ok();
                Reply::sorry(if kept {
                    "The key works, but there's no money on that OpenAI account. I kept the key. \
                     Add some there, then try again. Until then I think on this computer."
                } else {
                    "The key works, but there's no money on that OpenAI account."
                })
                .choice("Open the billing page", "open the openai billing page")
                .choice("Try again", "use the cloud")
            }
            trouble @ (Trouble::Unreachable | Trouble::Other(_) | Trouble::Stopped) if had_it => {
                Reply::sorry(format!(
                    "The cloud didn't answer, so I stay with the model here: {trouble}."
                ))
                .choice("Try again", "use the cloud")
            }
            trouble => {
                session.pending = Some(Pending::Key(what_for));
                key_box(match trouble {
                    Trouble::WrongKey => "OpenAI doesn't accept that key, so I didn't keep it. \
                                          Paste it again, or make a new one."
                        .to_string(),
                    Trouble::NotAllowed => "OpenAI knows that key, but it isn't allowed to use \
                                            the model. Make one with all permissions and paste it."
                        .to_string(),
                    Trouble::Unreachable => "I can't reach OpenAI, so I couldn't check the key \
                                             and didn't keep it. Look at your internet and paste \
                                             it again."
                        .to_string(),
                    other => format!("That didn't work, and I didn't keep the key: {other}."),
                })
            }
        }
    }

    /// Say something with the key. That checks the key, the balance and the
    /// voice at once, and the user hears what they get.
    fn start_cloud_voice(
        &mut self,
        session: &mut Session,
        key: &Secret,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing("Trying the key".into()));
        let voice = self.voice_with(key.reveal().trim().to_string());
        let gate = self.parts.gate.clone();
        let tried = self.speaker.try_out(&voice, &gate, FIRST_WORDS);
        let had_it = keys::cloud_key().as_deref() == Some(key.reveal().trim());
        match tried {
            Ok(()) => {
                if let Err(e) = keys::keep(key) {
                    return Reply::sorry(e);
                }
                self.settings.voice.cloud = true;
                self.settings.voice.speak = true;
                if !had_it && self.brain.cloud.is_some() {
                    // The one from before still has the old key.
                    self.brain.cloud =
                        (self.parts.cloud_from)(&self.settings.cloud, keys::cloud_key());
                }
                if let Err(e) = self.settings.save() {
                    self.log("WARN", &e);
                }
                self.spoke_already = true;
                Reply::say(
                    "The cloud voice is on. It's an AI voice from OpenAI: they get the words I \
                     say out loud and bill your key, usually less than a cent an answer. Should \
                     it also say what comes from your files, lists and chats?",
                )
                .choice("Yes, everything", "use the cloud voice for everything")
                .choice(
                    "No, keep my things here",
                    "keep my things off the cloud voice",
                )
                .choice("Back to the local voice", "use the local voice")
            }
            Err(Trouble::NoBalance) => {
                // The key is good, so nobody has to paste it twice.
                let kept = keys::keep(key);
                Reply::sorry(match kept {
                    Ok(()) => {
                        "The key works, but there's no money on that OpenAI account. I kept the \
                         key. Add some there, then try again. Until then I use the voice here."
                    }
                    Err(_) => "The key works, but there's no money on that OpenAI account.",
                })
                .choice("Open the billing page", "open the openai billing page")
                .choice("Try again", "use the cloud voice")
            }
            Err(Trouble::Unreachable) if had_it => {
                Reply::sorry("I can't reach OpenAI right now, so I stay with the voice here.")
                    .choice("Try again", "use the cloud voice")
            }
            Err(trouble) => {
                session.pending = Some(Pending::Key(KeyFor::Voice));
                key_box(match trouble {
                    Trouble::WrongKey => {
                        "OpenAI doesn't accept that key, so I didn't keep it. Paste it again, or \
                         make a new one."
                            .to_string()
                    }
                    Trouble::NotAllowed => {
                        "OpenAI knows that key, but it isn't allowed to use the voice. Make one \
                         with all permissions and paste it."
                            .to_string()
                    }
                    Trouble::Unreachable => {
                        "I can't reach OpenAI, so I couldn't check the key and didn't keep it. \
                         Look at your internet and paste it again."
                            .to_string()
                    }
                    other => format!("That didn't work, and I didn't keep the key. {other}"),
                })
            }
        }
    }
}

/// Ask for the key: what it is for, who sends the bill, and where it goes.
pub(super) fn ask_for_key(session: &mut Session, what_for: KeyFor) -> Reply {
    session.pending = Some(Pending::Key(what_for));
    key_box(match what_for {
        KeyFor::Voice => {
            "The cloud voice is made by OpenAI, and it needs a key from your account there. They \
             bill you for what I say with it, usually less than a cent an answer. Paste the key. \
             It stays on this computer, and never shows in our chat."
        }
        KeyFor::Model(_) => {
            "Thinking in the cloud uses a model from OpenAI, and it needs a key from your account \
             there. They bill you, usually less than a cent a question. Paste the key. It stays \
             on this computer, and never shows in our chat."
        }
        KeyFor::Later => {
            "Paste your key from OpenAI. It stays on this computer, never shows in our chat, and \
             nothing uses it until you say what for."
        }
    })
}

fn key_box(text: impl Into<String>) -> Reply {
    Reply {
        secret: Some(KEY_BOX.to_string()),
        ..Reply::ask_back(text)
    }
    .choice("Where do I get one?", "where do i get an openai key")
    .choice("Not now", "no")
}

/// The voice that says something when none was picked.
pub fn usual_voice() -> &'static str {
    DEFAULT_VOICE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn his_volume_is_his_own() {
        use Level::{Down, Set, Up};
        for (text, wanted) in [
            ("talk louder", Some(Up)),
            ("can you speak up please", Some(Up)),
            ("i can't hear you", Some(Up)),
            ("you're too quiet", Some(Up)),
            ("raise your voice a bit", Some(Up)),
            ("turn your voice up", Some(Up)),
            ("make paco's voice louder", Some(Up)),
            ("speak softer", Some(Down)),
            ("don't talk so loud", Some(Down)),
            ("you are too loud", Some(Down)),
            ("lower your voice", Some(Down)),
            ("voice volume down", Some(Down)),
            ("voice at 70", Some(Set(70))),
            ("set your voice to 40%", Some(Set(40))),
            ("voice to max", Some(Set(100))),
            // About something else.
            ("louder", None),
            ("turn it up", None),
            ("turn the volume up", None),
            ("make the music louder", None),
            ("be quiet", None),
            ("talk to me about loud frogs", None),
            ("turn up the microphone", None),
            ("speak out loud", None),
        ] {
            let got = match voice_wish(text) {
                Some(VoiceWish::Loud(level)) => Some(level),
                _ => None,
            };
            assert_eq!(got, wanted, "{text}");
        }
        assert_eq!(
            voice_wish("how loud is your voice"),
            Some(VoiceWish::HowLoud)
        );
    }

    #[test]
    fn the_cloud_voice_can_be_asked_for_in_many_ways() {
        for text in [
            "use the cloud voice",
            "i want to change to cloud for voice",
            "switch to the cloud voice",
            "turn on cloud voice",
            "change your voice to the cloud one",
            "cloud voice",
            "talk with the cloud voice",
            "set voice to cloud please",
        ] {
            assert_eq!(voice_wish(text), Some(VoiceWish::Cloud), "{text}");
        }
        for text in [
            "use the local voice",
            "turn off the cloud voice",
            "go back to the local voice",
            "local voice",
            "i don't want the cloud voice",
            "switch back to the robot voice",
            "stop using the cloud voice",
        ] {
            assert_eq!(voice_wish(text), Some(VoiceWish::Here), "{text}");
        }
        assert_eq!(
            voice_wish("use the cloud voice for everything"),
            Some(VoiceWish::Everything(true))
        );
        assert_eq!(
            voice_wish("keep my things off the cloud voice"),
            Some(VoiceWish::Everything(false))
        );
        assert_eq!(
            voice_wish("change your voice to echo"),
            Some(VoiceWish::Named("echo".into()))
        );
        for text in [
            "what does the cloud voice cost?",
            "talk to me",
            "speak",
            "is the cloud on",
            "what is the local voice",
        ] {
            assert_eq!(voice_wish(text), None, "{text}");
        }
    }

    #[test]
    fn the_cloud_can_think_always_when_stuck_or_once() {
        let ask = |text: &str| Some(Intent::AskCloud(Some(text.into())));
        for (text, wish) in [
            (
                "Ask the cloud why Venus spins backwards",
                ask("why Venus spins backwards"),
            ),
            (
                "please ask the cloud: is glass a liquid?",
                ask("is glass a liquid?"),
            ),
            ("ask the cloud", Some(Intent::AskCloud(None))),
            ("ask the cloud about that", Some(Intent::AskCloud(None))),
            (
                "what does the cloud say about it",
                Some(Intent::AskCloud(None)),
            ),
            (
                "from now on think in the cloud",
                Some(Intent::SetMode(AiMode::Cloud)),
            ),
            (
                "only use the cloud when you're stuck",
                Some(Intent::SetMode(AiMode::Auto)),
            ),
            (
                "i don't want you to use the cloud",
                Some(Intent::SetMode(AiMode::Local)),
            ),
            ("is the cloud on", None),
            ("what is the cloud", None),
            ("open chatgpt", None),
            ("upload my photos to the cloud", None),
            ("draw a cloud", None),
        ] {
            assert_eq!(cloud_wish(text), wish, "{text}");
        }
    }

    #[test]
    fn a_key_for_the_cloud_is_no_other_key() {
        for (text, wish) in [
            ("change my openai key", Some(KeyWish::Give)),
            ("replace my key", Some(KeyWish::Give)),
            ("i want to enter my api key", Some(KeyWish::Give)),
            ("remove my openai key", Some(KeyWish::Remove)),
            ("forget my api key", Some(KeyWish::Remove)),
            (
                "do you have my openai key stored?",
                Some(KeyWish::IsThereOne),
            ),
            ("where do i get an openai key", Some(KeyWish::WhereFrom)),
            ("where did I put the spare key", None),
            ("change the key that opens you", None),
            ("make an ssh key", None),
            ("delete the file called key", None),
        ] {
            assert_eq!(key_wish(text), wish, "{text}");
        }
    }
}
