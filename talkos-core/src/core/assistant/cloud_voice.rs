//! Turning the cloud on and off, for the voice and for thinking, and the key
//! that both need.
//!
//! The voice on this computer is the default. The other one belongs to a
//! company: it hears the words it says and sends the user a bill. So turning
//! it on is always the user's own doing, says plainly what leaves, and is as
//! easy to turn back. What comes from the user's own things stays with the
//! voice here until the user says otherwise.

use std::time::{Duration, Instant};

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
use crate::t;

/// Where someone makes a key.
const KEY_PAGE: &str = "https://platform.openai.com/api-keys";
const BILLING_PAGE: &str = "https://platform.openai.com/settings/organization/billing";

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
    /// Another one in place of the one that is there.
    Replace,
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
        "change",
        "replace",
        "new",
        "another",
        "different",
        "other",
        "swap",
    ]) {
        return Some(KeyWish::Replace);
    }
    if has(&["enter", "add", "paste", "update", "set", "give", "put"]) {
        return Some(KeyWish::Give);
    }
    (kind && has(&["have", "stored", "saved"])).then_some(KeyWish::IsThereOne)
}

/// "Test 1", and "test 2" when the slider moves again soon. It is said also
/// when he is quiet otherwise: someone is setting his voice right then.
#[derive(Debug, Clone, Copy)]
pub(super) struct VoiceTest {
    pub(super) nth: u32,
    pub(super) said: bool,
    when: Instant,
}

impl VoiceTest {
    const SOON: Duration = Duration::from_secs(10);

    fn after(last: Option<Self>) -> Self {
        let last = last.filter(|last| last.when.elapsed() < Self::SOON);
        Self {
            nth: last.map_or(1, |last| last.nth + 1),
            said: false,
            when: Instant::now(),
        }
    }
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
                None => self.ask_for_key(session, KeyFor::Voice),
            },
            VoiceWish::Here => {
                let was_on = self.settings.voice.cloud;
                let reply = self.set_voice(
                    |v| {
                        v.cloud = false;
                        v.speak = true;
                    },
                    if was_on {
                        t!("cloud_voice.back_to_the_voice_on_this")
                    } else {
                        t!("cloud_voice.thats_the_voice_i_use_the")
                    },
                );
                match was_on && keys::cloud_key().is_some() {
                    true => {
                        reply.choice(t!("cloud_voice.remove_my_key_too"), "remove my openai key")
                    }
                    false => reply,
                }
            }
            VoiceWish::Everything(all) => self.set_voice(
                |v| v.cloud_says_everything = all,
                if all {
                    t!("cloud_voice.everything_i_say_out_loud_goes")
                } else {
                    t!("cloud_voice.what_comes_from_your_files_lists")
                },
            ),
            VoiceWish::Loud(to) => self.how_loud_he_talks(to),
            VoiceWish::HowLoud => {
                let at = self.settings.voice.volume;
                Reply::say(t!("cloud_voice.my_voice_is_at_70_is", at = at))
                    .choice_if(at < 100, t!("cloud_voice.louder"), "talk louder")
                    .choice_if(at > 0, t!("cloud_voice.softer"), "talk softer")
            }
            VoiceWish::Named(name) => {
                let reply = self.set_voice(|v| v.cloud_voice.clone_from(&name), "");
                if !reply.ok {
                    return reply;
                }
                if !self.settings.voice.cloud {
                    return Reply::say(t!("cloud_voice.ill_use_when_the_cloud_voice", name = name))
                        .choice(t!("cloud_voice.turn_it_on"), "use the cloud voice");
                }
                Reply::say(t!("cloud_voice.this_is", name = name)).for_anyone()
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
            return Reply::say(t!("cloud_voice.thats_as_loud_as_my_voice"))
                .choice(t!("cloud_voice.turn_the_computer_up"), "turn the volume up");
        }
        let said = match (to, now) {
            (_, 0) => t!("cloud_voice.my_voice_is_at_0_now").to_string(),
            (Level::Up, _) => t!("cloud_voice.louder_my_voice_is_at_now", now = now),
            (Level::Down, _) => t!("cloud_voice.softer_my_voice_is_at_now", now = now),
            (Level::Set(_), _) => t!("cloud_voice.my_voice_is_at_now", now = now),
        };
        self.speaker.set_volume(now);
        if self.by_menu {
            self.voice_test = Some(VoiceTest::after(self.voice_test.take()));
        }
        let reply = self.set_voice(|v| v.volume = now, &said).for_anyone();
        if self.settings.voice.speak {
            return reply;
        }
        reply.choice(t!("cloud_voice.speak_out_loud"), "speak out loud")
    }

    pub(super) fn about_key(&mut self, session: &mut Session, wish: KeyWish) -> Reply {
        match wish {
            // One that is there and good isn't asked for again.
            KeyWish::Give if keys::cloud_key().is_some() => {
                Reply::say(t!("cloud_voice.i_still_have_your_key"))
                    .choice(t!("cloud_voice.replace_it"), "change my openai key")
                    .choice(t!("cloud_voice.try_the_voice"), "use the cloud voice")
                    .choice(t!("cloud_voice.try_the_cloud_model"), "use the cloud")
            }
            KeyWish::Give => self.ask_for_key(session, self.what_the_key_is_for()),
            KeyWish::Replace => ask_for_key(session, self.what_the_key_is_for()),
            KeyWish::WhereFrom => {
                // The box stays open while the user is on that page.
                let waiting = session.pending.is_none();
                let opened = self.visit(KEY_PAGE);
                let words = if opened {
                    t!("cloud_voice.thats_the_page_where_openai_makes")
                } else {
                    t!("cloud_voice.openai_makes_keys_at_platform_openai")
                };
                if waiting {
                    session.pending = Some(Pending::Key(self.what_the_key_is_for()));
                }
                key_box(words)
            }
            KeyWish::AddMoney => match self.visit(BILLING_PAGE) {
                true => Reply::say(t!("cloud_voice.thats_your_billing_page_at_openai"))
                    .choice(t!("cloud_voice.try_the_voice"), "use the cloud voice")
                    .choice(t!("cloud_voice.try_the_cloud_model"), "use the cloud"),
                false => Reply::sorry(t!("cloud_voice.i_couldnt_open_a_browser_its")),
            },
            KeyWish::IsThereOne => match keys::cloud_key() {
                Some(_) => Reply::say(t!("cloud_voice.yes_theres_a_key_for_openai"))
                    .choice(t!("cloud_voice.replace_it"), "change my openai key")
                    .choice(t!("cloud_voice.remove_it"), "remove my openai key"),
                None => Reply::say(t!("cloud_voice.no_i_have_no_key_for")),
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
                    Ok(()) => Reply::say(t!("cloud_voice.your_key_is_gone_from_this")),
                    Err(e) => Reply::sorry(t!("cloud_voice.the_key_is_gone", e = e)),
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
            return key_box(t!("cloud_voice.that_doesnt_look_like_a_key"));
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
            [] => t!("cloud_voice.as_private_as_it_gets").to_string(),
            [one] => t!("cloud_voice.one_thing_is_on", about = one.about),
            some => {
                let on: Vec<String> = some.iter().map(|care| care.about.to_string()).collect();
                t!(
                    "cloud_voice.things_are_on",
                    some = some.len(),
                    on = together(&on)
                )
            }
        };
        text.push_str(&t!(
            "cloud_voice.off_our_chats_stay_on_this",
            closed = together(&closed)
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
        reply.choice(t!("cloud_voice.what_was_sent"), "what was sent")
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
        progress(Progress::Doing(t!("cloud_voice.trying_the_key").into()));
        let mut settings = self.settings.clone();
        if settings.cloud.model.is_empty() {
            settings.cloud.model = CloudSettings::USUAL_MODEL.to_string();
        }
        let known = key.reveal().trim().to_string();
        let Some(cloud) = (self.parts.cloud_from)(&settings.cloud, Some(known)) else {
            return Reply::sorry(t!("cloud_voice.the_address_of_the_cloud_in"))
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
                    return Reply::say(t!("cloud_voice.the_key_works_and_it_stays"))
                        .choice(t!("cloud_voice.thinking"), "use the cloud")
                        .choice(t!("cloud_voice.your_voice"), "use the cloud voice");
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
                    t!("cloud_voice.the_key_works_but_theres_no")
                } else {
                    t!("cloud_voice.the_key_works_but_theres_no_2")
                })
                .choice(
                    t!("cloud_voice.open_the_billing_page"),
                    "open the openai billing page",
                )
                .choice(t!("cloud_voice.try_again"), "use the cloud")
            }
            trouble => self.key_trouble(session, key, what_for, trouble),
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
        progress(Progress::Doing(t!("cloud_voice.trying_the_key").into()));
        let voice = self.voice_with(key.reveal().trim().to_string());
        let gate = self.parts.gate.clone();
        let tried = self
            .speaker
            .try_out(&voice, &gate, t!("cloud_voice.first_words"));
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
                Reply::say(t!("cloud_voice.the_cloud_voice_is_on_its"))
                    .choice(
                        t!("cloud_voice.yes_everything"),
                        "use the cloud voice for everything",
                    )
                    .choice(
                        t!("cloud_voice.no_keep_my_things_here"),
                        "keep my things off the cloud voice",
                    )
                    .choice(
                        t!("cloud_voice.back_to_the_local_voice"),
                        "use the local voice",
                    )
            }
            Err(Trouble::NoBalance) => {
                // The key is good, so nobody has to paste it twice.
                let kept = keys::keep(key);
                Reply::sorry(match kept {
                    Ok(()) => {
                        t!("cloud_voice.the_key_works_but_theres_no_3")
                    }
                    Err(_) => t!("cloud_voice.the_key_works_but_theres_no_2"),
                })
                .choice(
                    t!("cloud_voice.open_the_billing_page"),
                    "open the openai billing page",
                )
                .choice(t!("cloud_voice.try_again"), "use the cloud voice")
            }
            Err(trouble) => self.key_trouble(session, key, KeyFor::Voice, trouble),
        }
    }

    /// The key couldn't be used. Only a key that OpenAI itself turns down is
    /// asked for again: nobody pastes a good one twice because a line was down.
    fn key_trouble(
        &mut self,
        session: &mut Session,
        key: &Secret,
        what_for: KeyFor,
        trouble: Trouble,
    ) -> Reply {
        let voice = what_for == KeyFor::Voice;
        let kept = keys::cloud_key();
        let had_it = kept.as_deref() == Some(key.reveal().trim());
        let why = match trouble {
            Trouble::WrongKey if had_it => {
                self.because(t!("did_that.openai_said_no"));
                t!("cloud_voice.the_key_i_had_isnt_good").to_string()
            }
            Trouble::WrongKey => t!("cloud_voice.openai_doesnt_accept_that_key_so").to_string(),
            Trouble::NotAllowed if voice => {
                t!("cloud_voice.openai_knows_that_key_but_it_2").to_string()
            }
            Trouble::NotAllowed => t!("cloud_voice.openai_knows_that_key_but_it").to_string(),
            trouble => {
                // The one that worked isn't given up for one nobody could try.
                if kept.is_some() && !had_it {
                    return Reply::sorry(t!(
                        "cloud_voice.i_couldnt_try_the_new_key",
                        trouble = trouble
                    ))
                    .choice(t!("cloud_voice.replace_it"), "change my openai key");
                }
                if let Err(e) = keys::keep(key) {
                    return Reply::sorry(e);
                }
                let text = match voice {
                    true => t!("cloud_voice.no_voice_yet_key_is_safe", trouble = trouble),
                    false => t!("cloud_voice.no_cloud_yet_key_is_safe", trouble = trouble),
                };
                let again = match what_for {
                    KeyFor::Voice => "use the cloud voice",
                    _ => "use the cloud",
                };
                return Reply::sorry(text).choice(t!("cloud_voice.try_again"), again);
            }
        };
        if !had_it {
            self.because(t!("did_that.that_key_didnt_work"));
        }
        session.pending = Some(Pending::Key(what_for));
        key_box(why)
    }

    /// Ask for the key, and say why when there should have been one.
    pub(super) fn ask_for_key(&self, session: &mut Session, what_for: KeyFor) -> Reply {
        let home = paths::home_dir();
        if !home.is_dir() {
            return Reply::sorry(t!(
                "cloud_voice.your_home_folder_isnt_there",
                home = home.display()
            ));
        }
        let used = self.settings.voice.cloud || self.settings.ai.mode != AiMode::Local;
        let gone = used && keys::cloud_key().is_none();
        let mut reply = ask_for_key(session, what_for);
        self.because(match gone {
            true => t!("did_that.the_key_was_gone"),
            false => t!("did_that.there_was_no_key"),
        });
        if gone {
            let place = paths::friendly(&keys::place());
            reply.text = t!("cloud_voice.the_key_is_missing", place = place);
        }
        reply
    }
}

/// Ask for the key: what it is for, who sends the bill, and where it goes.
fn ask_for_key(session: &mut Session, what_for: KeyFor) -> Reply {
    session.pending = Some(Pending::Key(what_for));
    key_box(match what_for {
        KeyFor::Voice => {
            t!("cloud_voice.the_cloud_voice_is_made_by")
        }
        KeyFor::Model(_) => {
            t!("cloud_voice.thinking_in_the_cloud_uses_a")
        }
        KeyFor::Later => {
            t!("cloud_voice.paste_your_key_from_openai_it")
        }
    })
}

fn key_box(text: impl Into<String>) -> Reply {
    Reply {
        secret: Some(t!("cloud_voice.paste_your_key").to_string()),
        ..Reply::ask_back(text)
    }
    .choice(
        t!("cloud_voice.where_do_i_get_one"),
        "where do i get an openai key",
    )
    .choice(t!("cloud_voice.not_now"), "no")
}

/// The voice that says something when none was picked.
pub fn usual_voice() -> &'static str {
    DEFAULT_VOICE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_counts_up_and_starts_again_after_a_while() {
        let one = VoiceTest::after(None);
        let two = VoiceTest::after(Some(one));
        assert_eq!((one.nth, two.nth, two.said), (1, 2, false));
        let when = two.when.checked_sub(VoiceTest::SOON).unwrap();
        assert_eq!(VoiceTest::after(Some(VoiceTest { when, ..two })).nth, 1);
    }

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
            ("change my openai key", Some(KeyWish::Replace)),
            ("replace my key", Some(KeyWish::Replace)),
            ("i have a new api key", Some(KeyWish::Replace)),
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
