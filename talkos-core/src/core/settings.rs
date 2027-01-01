//! User settings, read from `~/.config/talkos/config.toml`.
//!
//! Every field has a default, so a missing or partial file works, and every
//! default is the most private choice there is. The cloud key is deliberately
//! not a setting (see `keys.rs`), so sharing the settings never leaks it.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use super::exec::consent::{Approved, Asking};
use super::{paths, settings_file};

/// Which AI may answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AiMode {
    /// Nothing leaves this computer.
    #[default]
    Local,
    /// Questions go to the cloud model.
    Cloud,
    /// Local first; cloud only when the local model cannot answer.
    Auto,
}

impl fmt::Display for AiMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            AiMode::Local => "local",
            AiMode::Cloud => "cloud",
            AiMode::Auto => "auto",
        })
    }
}

impl FromStr for AiMode {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        match text.trim().to_lowercase().as_str() {
            "local" => Ok(AiMode::Local),
            "cloud" => Ok(AiMode::Cloud),
            "auto" => Ok(AiMode::Auto),
            other => Err(format!("'{other}' is not local, cloud or auto")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    /// "es" for Spanish. Empty follows the system.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub language: String,
    pub ai: AiSettings,
    pub local: LocalSettings,
    pub cloud: CloudSettings,
    pub files: FileSettings,
    pub voice: VoiceSettings,
    pub desktop: DesktopSettings,
    pub commands: CommandSettings,
    pub terminal: TerminalSettings,
    pub screen: ScreenSettings,
    pub weather: WeatherSettings,
    pub web: WebSettings,
    pub window: WindowSettings,
    pub chats: ChatSettings,
    pub self_repair: SelfSettings,
    pub paco: PacoSettings,
}

/// Looking things up on the web.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebSettings {
    /// "ask", "always" or "never": what he does when nobody here knows.
    pub look_up: LookUp,
    /// Another encyclopedia that runs the same software, or the same one in
    /// another language. Empty for the usual one.
    pub site: String,
    /// A picture he got opens right away. Otherwise it is small in his answer,
    /// and a press opens it.
    pub open_pictures: bool,
    /// How often he searches the web in a month with a key of yours. It stays
    /// under what is given away, so nobody gets a bill by accident.
    pub most_searches: u32,
}

impl WebSettings {
    /// Both sites give about 1,000 away each month.
    pub const USUAL_MOST: u32 = 950;
}

impl Default for WebSettings {
    fn default() -> Self {
        Self {
            look_up: LookUp::default(),
            site: String::new(),
            open_pictures: false,
            most_searches: Self::USUAL_MOST,
        }
    }
}

/// How long the model on this computer thinks before it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Thinking {
    /// It answers right away.
    #[default]
    Low,
    /// It thinks it through first, which takes longer.
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LookUp {
    /// Shows the words first, and waits for a yes.
    #[default]
    Ask,
    Always,
    Never,
}

/// How Paco is with someone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PacoSettings {
    /// "asked", "matters" or "everything": what he says without being asked.
    pub brings_up: BringsUp,
    /// "a_word" or "a_sentence": what he says after a change that is in plain
    /// sight.
    pub after_a_change: AfterAChange,
    /// "off", "ask" or "every_day": whether he updates the system while nobody
    /// is there. The other parts have the same three.
    pub housekeeping: Housekeeping,
    pub snaps: Housekeeping,
    pub flatpaks: Housekeeping,
    /// What updates leave behind.
    pub clean_up: Housekeeping,
    /// The programs inside the hardware. Never "every_day".
    pub firmware: Housekeeping,
    /// Without a hand on the computer for this long, nobody is there.
    pub away_minutes: u32,
    /// Whether the files get backed up once a day while the drive for it is
    /// there.
    pub backs_up: bool,
    /// Formulas with what each letter stands for, a step on every line and an
    /// example. Otherwise in signs, as short as it goes.
    pub math_in_words: bool,
    /// Percentiles and the shape as Excel has them, or as many textbooks do.
    pub counts_like_excel: bool,
    /// Several things stand under each other, one a line.
    pub makes_lists: bool,
    /// Whether he sounds like himself, or like nobody in particular. It is
    /// only about the tone.
    pub character: bool,
    /// The tools of the AI that they switched off, by their names in the code.
    pub tools_off: Vec<String>,
}

impl Default for PacoSettings {
    fn default() -> Self {
        Self {
            brings_up: BringsUp::default(),
            after_a_change: AfterAChange::default(),
            housekeeping: Housekeeping::Off,
            snaps: Housekeeping::Off,
            flatpaks: Housekeeping::Off,
            clean_up: Housekeeping::AskFirst,
            firmware: Housekeeping::Off,
            away_minutes: 10,
            backs_up: false,
            math_in_words: true,
            counts_like_excel: true,
            makes_lists: true,
            character: true,
            tools_off: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Housekeeping {
    #[default]
    #[serde(rename = "off")]
    Off,
    /// Says when there is something to update, and waits for a yes.
    #[serde(rename = "ask")]
    AskFirst,
    #[serde(rename = "every_day")]
    EveryDay,
}

/// What Paco says after a change that anybody can see.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AfterAChange {
    #[default]
    AWord,
    ASentence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BringsUp {
    /// Nothing by himself. Asking still gets the whole answer.
    #[serde(rename = "asked")]
    WhenAsked,
    #[default]
    #[serde(rename = "matters")]
    WhatMatters,
    #[serde(rename = "everything")]
    Everything,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub mode: AiMode,
    /// "low" or "high": how long the model here thinks before it answers.
    pub thinking: Thinking,
    /// Longest answer, in tokens.
    pub max_answer_tokens: u32,
}

impl AiSettings {
    /// Room for a letter, a story or a program. How long an answer gets is for
    /// the question to say, and this only stops one that never ends.
    pub const LONGEST: u32 = 2_000;
    /// What it was, and what a file from then says.
    const LONGEST_ONCE: u32 = 512;
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            mode: AiMode::Local,
            thinking: Thinking::default(),
            max_answer_tokens: Self::LONGEST,
        }
    }
}

/// A model that runs on this computer through Ollama.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalSettings {
    pub endpoint: String,
    pub model: String,
    /// A different model for one kind of work, where one is better at it.
    /// Empty means the model above, so a small computer needs only one.
    pub understand_model: String,
    pub explain_model: String,
    pub code_model: String,
    /// Small model that lets search go by meaning. Empty turns that off;
    /// search by words always works.
    pub embedding_model: String,
    /// Context window asked of the model. The conversation is trimmed to fit.
    pub context_tokens: u32,
    pub timeout_secs: u64,
}

impl LocalSettings {
    /// Room for the rules, the skills, the chat, some pages and an answer.
    pub const USUAL_ROOM: u32 = 16_384;
    /// What it was, and what a file from then says.
    const USUAL_ROOMS_ONCE: [u32; 2] = [4096, 8192];

    /// Fits a laptop or a virtual machine without a graphics card.
    pub fn small() -> Self {
        Self {
            endpoint: "http://127.0.0.1:11434".to_string(),
            model: "qwen3.5:4b".to_string(),
            understand_model: String::new(),
            explain_model: String::new(),
            code_model: String::new(),
            embedding_model: "nomic-embed-text".to_string(),
            context_tokens: Self::USUAL_ROOM,
            timeout_secs: 180,
        }
    }

    /// For a graphics card with around 24 GB of memory.
    pub fn large() -> Self {
        Self {
            model: "qwen3.5:9b".to_string(),
            context_tokens: 32_768,
            timeout_secs: 120,
            ..Self::small()
        }
    }
}

impl Default for LocalSettings {
    fn default() -> Self {
        Self::small()
    }
}

/// Any service that speaks the OpenAI chat format.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CloudSettings {
    pub base_url: String,
    /// Empty until the user picks one, which also keeps cloud off.
    pub model: String,
    /// Whether text found in the user's files and past chats may be included
    /// in a question that goes to the cloud.
    pub share_personal_context: bool,
    /// Whether an answer may say that a model in the cloud could do it, where
    /// the one here can't.
    pub offer_it: bool,
    /// Whether to ask each time before something from this computer goes to a
    /// cloud that they chose.
    pub ask_first: bool,
    /// Whether the model on this computer goes on when the one in the cloud
    /// can't: no net, no money left, a limit. Never the other way round.
    pub local_takes_over: bool,
    pub timeout_secs: u64,
}

impl CloudSettings {
    /// What thinks in the cloud when the user turns that on and names nothing.
    pub const USUAL_MODEL: &'static str = "gpt-6-luna";
}

impl Default for CloudSettings {
    fn default() -> Self {
        Self {
            base_url: "https://api.openai.com/v1".to_string(),
            model: String::new(),
            share_personal_context: false,
            offer_it: true,
            ask_first: false,
            local_takes_over: true,
            timeout_secs: 120,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FileSettings {
    /// Folders whose contents may be read and indexed. Empty by default:
    /// looking inside files is something the user turns on, folder by folder.
    /// Finding files by name needs no index and always works.
    pub indexed_folders: Vec<String>,
    /// When each of them got there, and how. One from before this was written
    /// down has nothing here.
    pub allowed: BTreeMap<String, Allowed>,
    /// What he may do in each. One that he may read and that has nothing here
    /// is from before there was a choice, and may be changed as well.
    pub may: BTreeMap<String, May>,
    /// Where Paco puts what he gets for them, and what one press saves. Empty is
    /// the desktop.
    pub save_to: String,
}

/// What he may do in a folder, the strictest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum May {
    /// Not even look.
    Never,
    Read,
    Change,
}

/// A yes to reading inside a folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Allowed {
    /// "2026-12-22 21:40"
    pub at: String,
    /// They said it in the menu, and not in a chat.
    pub by_menu: bool,
    /// It was there already, and they said it may stay.
    pub kept: bool,
}

/// Paco talking and TalkOS listening are two switches, both off at first.
/// Nothing depends on either.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceSettings {
    /// Say answers out loud as well.
    pub speak: bool,
    /// Whether the microphone may be used at all. Speaking to TalkOS is
    /// experimental and only the shell can do it.
    pub listen: bool,
    /// Say them with a voice in the cloud. The words go to its maker.
    pub cloud: bool,
    /// The cloud voice may also say what comes from the user's own files,
    /// lists, chats and commands. Otherwise the voice here says those.
    pub cloud_says_everything: bool,
    /// Which of the cloud voices. Empty means the one that suits Paco.
    pub cloud_voice: String,
    /// A Piper voice file, for a better sound than Ubuntu's own.
    pub piper_voice: String,
    /// How loud he talks, 0 to 100, apart from the computer's own volume.
    pub volume: u8,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            speak: false,
            listen: false,
            cloud: false,
            cloud_says_everything: false,
            cloud_voice: String::new(),
            piper_voice: String::new(),
            volume: crate::core::tts::loudness::USUAL,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WeatherSettings {
    /// Where "what's the weather" is about. Asked for once.
    pub town: String,
    /// "c" or "f", once it was said. Until then what is usual here.
    pub unit: String,
}

/// The Smart Terminal's own window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WindowSettings {
    /// The newest message, its buttons and the line to type in are at the
    /// bottom. Otherwise all three are at the top.
    pub newest_at_bottom: bool,
    /// The mic beside the line to type in. Whether TalkOS may listen is
    /// another switch, and until listening works well it is only in the way.
    /// The name is a new one, because older files say yes to it for everyone.
    pub shows_mic: bool,
    /// The settings menu without its small x. Esc closes it too.
    pub no_x_in_the_menu: bool,
    /// No line for what plays while its own window is out of sight.
    pub hides_player: bool,
    /// Something opens on another desktop, and they stay where they are.
    pub stays_when_opening: bool,
    /// A new desktop is made, and they are taken there.
    pub goes_to_new: bool,
    /// Programs that draw on a whole terminal, like htop, get a terminal
    /// window of their own. Otherwise they run in here.
    pub programs_apart: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatSettings {
    /// Delete one chat without asking first. It can come back for a few
    /// seconds. Deleting all of them always asks.
    pub delete_without_asking: bool,
    /// How many GB of what he got to read for each answer stay here, for the
    /// button under the answer. The oldest go first.
    pub what_he_read_gb: u32,
}

impl Default for ChatSettings {
    fn default() -> Self {
        Self {
            delete_without_asking: false,
            what_he_read_gb: 1,
        }
    }
}

/// Running commands for the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CommandSettings {
    /// "more", "normal" or "less". Losing data, sending something out and
    /// commands that can't be judged ask in every case.
    pub ask: Asking,
    /// "ask", "looks" or "always": which commands run with a slip of the
    /// finger put right, without asking.
    pub typos: Typos,
    /// What runs without a question. All of it is off at first.
    pub approved: Approved,
    /// "never", "asked" or "always": when to show the commands that carried
    /// out a request.
    pub show: Showing,
    /// Nothing runs that is written in Bash, whoever wrote it. What he can do
    /// without it goes on.
    pub no_bash: bool,
    /// "every time", "15 minutes" or "until locked": how long one click is
    /// enough for the administrator's work after a password was typed. The
    /// password itself is never kept.
    pub password_lasts: PasswordLasts,
}

/// For how long nobody is asked for the password again, in the same window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum PasswordLasts {
    /// For one job.
    EveryTime,
    Seconds(u64),
    /// The screen being locked counts too.
    UntilLocked,
}

impl Default for PasswordLasts {
    fn default() -> Self {
        Self::Seconds(15 * 60)
    }
}

/// What can't be read is the strictest there is.
impl From<String> for PasswordLasts {
    fn from(text: String) -> Self {
        let text = text.trim().to_lowercase();
        if text == "until locked" {
            return Self::UntilLocked;
        }
        let mut words = text.split_whitespace();
        let count: Option<u64> = words.next().and_then(|count| count.parse().ok());
        let each = match words.next().map(|unit| unit.trim_end_matches('s')) {
            Some("second") => 1,
            Some("minute") => 60,
            Some("hour") => 3600,
            _ => 0,
        };
        match count.and_then(|count| count.checked_mul(each)) {
            Some(seconds @ 1..) if words.next().is_none() => Self::Seconds(seconds),
            _ => Self::EveryTime,
        }
    }
}

impl From<PasswordLasts> for String {
    fn from(lasts: PasswordLasts) -> Self {
        let seconds = match lasts {
            PasswordLasts::EveryTime => return "every time".into(),
            PasswordLasts::UntilLocked => return "until locked".into(),
            PasswordLasts::Seconds(seconds) => seconds,
        };
        let (count, unit) = match seconds {
            s if s % 3600 == 0 => (s / 3600, "hour"),
            s if s % 60 == 0 => (s / 60, "minute"),
            s => (s, "second"),
        };
        let many = if count == 1 { "" } else { "s" };
        [count.to_string().as_str(), " ", unit, many].concat()
    }
}

/// What happens with a command that was typed with a slip in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Typos {
    /// Always show the right one first.
    Ask,
    /// One that only looks runs put right. One that changes something asks.
    #[default]
    Looks,
    /// Changes run put right too. What can't be undone still asks.
    Always,
}

/// When the commands behind an answer are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Showing {
    Never,
    /// "Show me what you ran."
    #[default]
    Asked,
    Always,
}

/// Seeing what the user sees.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ScreenSettings {
    /// Read the text of the window in front, when asked and only then.
    pub look: bool,
    /// Reading aids for apps were off before this turned them on.
    pub access_was_off: bool,
}

/// What the user does in an ordinary terminal, and the list of commands.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(from = "TerminalAsWritten")]
pub struct TerminalSettings {
    /// See commands and what they print, so nothing has to be copied. Off
    /// until the user says yes.
    pub watch: bool,
    /// The user was asked about it and answered.
    pub asked: bool,
    /// The hello asked about it once, whatever was said then.
    pub brought_up: bool,
    /// How many commands stay in the list, those that ran through TalkOS too.
    pub keep: Keep,
}

/// Before it was a question, `watch` was on for everyone. That was nobody's
/// choice, so it counts as not asked. Only turning it off was a choice.
#[derive(Deserialize)]
struct TerminalAsWritten {
    watch: Option<bool>,
    asked: Option<bool>,
    #[serde(default)]
    brought_up: bool,
    #[serde(default)]
    keep: Keep,
}

impl From<TerminalAsWritten> for TerminalSettings {
    fn from(written: TerminalAsWritten) -> Self {
        let asked = written.asked.unwrap_or(written.watch == Some(false));
        Self {
            watch: asked && written.watch == Some(true),
            asked,
            brought_up: written.brought_up,
            keep: written.keep,
        }
    }
}

/// How many commands stay in the list: from one to no limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "toml::Value", into = "toml::Value")]
pub enum Keep {
    Newest(u32),
    NoLimit,
}

impl Default for Keep {
    fn default() -> Self {
        Self::Newest(500)
    }
}

impl TryFrom<toml::Value> for Keep {
    type Error = String;

    fn try_from(written: toml::Value) -> Result<Self, String> {
        match written {
            toml::Value::Integer(n) if n >= 1 => {
                Ok(u32::try_from(n).map_or(Self::NoLimit, Self::Newest))
            }
            toml::Value::String(word) if word == "no limit" => Ok(Self::NoLimit),
            other => Err(format!(
                "{other} is neither a number from 1 nor \"no limit\""
            )),
        }
    }
}

impl From<Keep> for toml::Value {
    fn from(keep: Keep) -> Self {
        match keep {
            Keep::Newest(n) => Self::Integer(n.into()),
            Keep::NoLimit => Self::String("no limit".into()),
        }
    }
}

impl std::fmt::Display for Keep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Newest(1) => f.write_str("only the last command"),
            Self::Newest(n) => write!(f, "the last {n} commands"),
            Self::NoLimit => f.write_str("every command"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopSettings {
    /// The key that opens the Smart Terminal, in GNOME accelerator format.
    pub hotkey: String,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            hotkey: "<Super>space".to_string(),
        }
    }
}

/// How a change to TalkOS itself is tested and built, run from its source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SelfSettings {
    pub check: String,
    pub build: String,
}

impl Default for SelfSettings {
    fn default() -> Self {
        Self {
            check: "cargo test --quiet -p talkos-core -p talkos-service".to_string(),
            build: "cargo build --quiet --release -p talkos-service".to_string(),
        }
    }
}

/// A setting that lets TalkOS read, keep, say or send something.
pub struct Care {
    /// Where it is in the settings file.
    pub key: &'static str,
    /// What it is about, as in "looking at the window in front: off".
    pub about: &'static str,
    /// The most private choice there is, as it stands in the file.
    pub private: &'static str,
    /// What to say to get there.
    pub say: &'static str,
}

/// Each of these starts at its most private choice, and opening one up is
/// something the user does on purpose. A test compares this list with the
/// settings themselves, so a new one can't be forgotten.
pub const CARE: &[Care] = &[
    Care {
        key: "ai.mode",
        about: "sending questions to a model in the cloud",
        private: "\"local\"",
        say: "local only",
    },
    Care {
        key: "cloud.share_personal_context",
        about: "what I know about you and our older chats go along to the cloud",
        private: "false",
        say: "keep what you know about me and our older chats out of the cloud",
    },
    Care {
        key: "files.indexed_folders",
        about: "reading inside your files",
        private: "[]",
        say: "stop reading my files",
    },
    Care {
        key: "voice.listen",
        about: "the microphone",
        private: "false",
        say: "microphone off",
    },
    Care {
        key: "voice.cloud",
        about: "a voice in the cloud",
        private: "false",
        say: "use the local voice",
    },
    Care {
        key: "voice.cloud_says_everything",
        about: "reading you your own things with the cloud voice",
        private: "false",
        say: "keep my things off the cloud voice",
    },
    Care {
        key: "screen.look",
        about: "reading the window in front when you ask",
        private: "false",
        say: "stop looking at my screen",
    },
    Care {
        key: "terminal.watch",
        about: "seeing what happens in your terminal",
        private: "false",
        say: "stop watching my terminal",
    },
    Care {
        key: "web.look_up",
        about: "looking things up on the web without asking",
        private: "\"ask\"",
        say: "ask me before you look things up",
    },
    Care {
        key: "weather.town",
        about: "asking a weather service about your town",
        private: "\"\"",
        say: "forget my town",
    },
];

impl Settings {
    /// One setting as it stands in the file.
    fn written(&self, key: &str) -> String {
        let all = toml::Value::try_from(self).ok();
        let (part, name) = key.split_once('.').unwrap_or((key, ""));
        all.as_ref()
            .and_then(|all| all.get(part)?.get(name))
            .map_or(String::new(), toml::Value::to_string)
    }

    /// What is set differently, in words for the timeline: "terminal.keep from
    /// 500 to 2000". What is the user's own, like a town or a folder, is only
    /// named.
    pub fn changed_since(&self, before: &Self) -> Vec<String> {
        const THEIRS: &[&str] = &[
            "weather.town",
            "files.indexed_folders",
            "files.allowed",
            "cloud.base_url",
        ];
        let flat = |settings: &Self| -> Vec<(String, String)> {
            let all = toml::Value::try_from(settings).ok();
            let parts = all.as_ref().and_then(toml::Value::as_table);
            parts
                .into_iter()
                .flatten()
                .flat_map(|(part, inside)| {
                    let names = inside.as_table().into_iter().flatten();
                    names.map(move |(name, value)| (format!("{part}.{name}"), value.to_string()))
                })
                .collect()
        };
        let old = flat(before);
        flat(self)
            .into_iter()
            .filter_map(|(key, now)| {
                let was = &old.iter().find(|(name, _)| *name == key)?.1;
                (*was != now).then(|| match THEIRS.contains(&key.as_str()) {
                    true => format!("{key} changed"),
                    false => format!("{key} from {was} to {now}"),
                })
            })
            .collect()
    }

    /// What isn't at its most private choice at the moment.
    pub fn opened_up(&self) -> Vec<&'static Care> {
        CARE.iter()
            .filter(|care| self.written(care.key) != care.private)
            .collect()
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        paths::config_dir().join("config.toml")
    }

    /// Reads the settings. A mistake in there costs the one value it is in, and
    /// [`Self::unread`] names its line. Only a file that can't be opened at all
    /// is an error.
    pub fn load() -> Result<Self, String> {
        settings_file::load(&Self::path())
    }

    /// The lines that couldn't be read the last time.
    pub fn unread() -> Vec<settings_file::Unread> {
        settings_file::unread(&Self::path())
    }

    /// Writes what is different now. All else in the file stays as it stands
    /// there, also what somebody wrote by hand meanwhile.
    pub fn save(&self) -> Result<(), String> {
        settings_file::save(self, &Self::path())
    }

    /// Some usual values are others today than when every one of them was
    /// written into the file, and nobody chose the old ones.
    pub(super) fn usual_ones_of_today(&mut self) {
        if self.ai.max_answer_tokens == AiSettings::LONGEST_ONCE {
            self.ai.max_answer_tokens = AiSettings::LONGEST;
        }
        self.usual_room_of_today();
    }

    /// The same, only for how much the model on this computer reads at once.
    pub(super) fn usual_room_of_today(&mut self) {
        if LocalSettings::USUAL_ROOMS_ONCE.contains(&self.local.context_tokens) {
            self.local.context_tokens = LocalSettings::USUAL_ROOM;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_reads_keeps_or_sends_starts_at_its_most_private() {
        let open: Vec<&str> = Settings::default()
            .opened_up()
            .iter()
            .map(|care| care.key)
            .collect();
        assert!(open.is_empty(), "{open:?}");
    }

    /// Someone who adds a setting has to say which kind it is.
    #[test]
    fn every_setting_is_known_to_be_about_data_or_not() {
        const NOT_ABOUT_DATA: &[&str] = &[
            "ai.max_answer_tokens",
            // Which encyclopedia, not when.
            "web.site",
            "web.open_pictures",
            // How often, when it may.
            "web.most_searches",
            // Less than what a yes to reading allows, or files changed here.
            "files.may",
            // Since when, and nothing is read because of it.
            "files.allowed",
            // A copy on this computer, when they press for it.
            "files.save_to",
            // Where a model is and which one. These alone send nothing.
            "cloud.base_url",
            "cloud.model",
            // A line of words. Nothing goes out before someone presses it.
            "cloud.offer_it",
            // Counts from when the cloud was chosen, and that is the choice.
            "cloud.ask_first",
            // From the cloud to this computer, and never back.
            "cloud.local_takes_over",
            "cloud.timeout_secs",
            "local.endpoint",
            "local.model",
            "local.understand_model",
            "local.explain_model",
            "local.code_model",
            "local.embedding_model",
            "local.context_tokens",
            "local.timeout_secs",
            "voice.speak",
            "voice.cloud_voice",
            "voice.volume",
            "voice.piper_voice",
            "desktop.hotkey",
            "commands.ask",
            "commands.typos",
            "commands.approved",
            "commands.no_bash",
            "commands.password_lasts",
            "paco.brings_up",
            "paco.after_a_change",
            // How his answers look.
            "paco.math_in_words",
            "paco.makes_lists",
            "paco.character",
            // Less than what it may use otherwise.
            "paco.tools_off",
            "paco.counts_like_excel",
            // Off until someone says yes, with their password.
            "paco.housekeeping",
            "paco.snaps",
            "paco.flatpaks",
            "paco.clean_up",
            "paco.firmware",
            "paco.away_minutes",
            "paco.backs_up",
            "commands.show",
            "screen.access_was_off",
            // How long the list of commands gets, and whether someone was
            // asked. What may be in it is "terminal.watch".
            "ai.thinking",
            "terminal.asked",
            "terminal.brought_up",
            "terminal.keep",
            "weather.unit",
            "window.newest_at_bottom",
            "window.shows_mic",
            "window.no_x_in_the_menu",
            "window.hides_player",
            "window.stays_when_opening",
            "window.goes_to_new",
            "window.programs_apart",
            "chats.delete_without_asking",
            "chats.what_he_read_gb",
            "self_repair.check",
            "self_repair.build",
        ];
        let all = toml::Value::try_from(Settings::default()).unwrap();
        let mut there = Vec::new();
        for (part, inside) in all.as_table().unwrap() {
            for name in inside.as_table().unwrap().keys() {
                there.push(format!("{part}.{name}"));
            }
        }
        for key in &there {
            let kinds = usize::from(CARE.iter().any(|care| care.key == key))
                + usize::from(NOT_ABOUT_DATA.contains(&key.as_str()));
            assert_eq!(kinds, 1, "{key} has to be in one of the two lists");
        }
        for key in CARE
            .iter()
            .map(|care| care.key)
            .chain(NOT_ABOUT_DATA.iter().copied())
        {
            assert!(there.iter().any(|known| known == key), "{key} is gone");
        }
    }

    #[test]
    fn seeing_the_terminal_that_nobody_chose_is_a_question_again() {
        let read = |text: &str| toml::from_str::<Settings>(text).unwrap().terminal;
        let (was_on, was_off) = (
            read("[terminal]\nwatch = true\n"),
            read("[terminal]\nwatch = false\n"),
        );
        assert!(!was_on.watch && !was_on.asked);
        assert!(!was_off.watch && was_off.asked);
        assert_eq!(was_on.keep, Keep::Newest(500));
        for keep in [Keep::Newest(1), Keep::Newest(2000), Keep::NoLimit] {
            let settings = Settings {
                terminal: TerminalSettings {
                    watch: true,
                    asked: true,
                    brought_up: false,
                    keep,
                },
                ..Settings::default()
            };
            let written = toml::to_string(&settings).unwrap();
            assert_eq!(read(&written), settings.terminal, "{written}");
        }
        assert!(toml::from_str::<Settings>("[terminal]\nkeep = 0\n").is_err());
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let settings: Settings =
            toml::from_str("[ai]\nmode = \"auto\"\n[cloud]\nmodel = \"some-model\"\n").unwrap();
        assert_eq!(settings.ai.mode, AiMode::Auto);
        assert_eq!(settings.cloud.model, "some-model");
        assert_eq!(settings.local, LocalSettings::small());
        assert_eq!(settings.ai.max_answer_tokens, AiSettings::LONGEST);
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let mut settings = Settings {
            local: LocalSettings::large(),
            ..Settings::default()
        };
        settings.files.indexed_folders = vec!["~/Documents".into()];
        let text = toml::to_string_pretty(&settings).unwrap();
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), settings);
    }
}
