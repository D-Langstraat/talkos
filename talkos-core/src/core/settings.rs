//! User settings, read from `~/.config/talkos/config.toml`.
//!
//! Every field has a default, so a missing or partial file works, and every
//! default is the most private choice there is. The cloud key is deliberately
//! not a setting (see `keys.rs`), so sharing the settings never leaks it.

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::exec::consent::Asking;
use super::paths;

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
    pub window: WindowSettings,
    pub chats: ChatSettings,
    pub self_repair: SelfSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub mode: AiMode,
    /// Longest answer, in tokens.
    pub max_answer_tokens: u32,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            mode: AiMode::Local,
            max_answer_tokens: 512,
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
    /// Fits a laptop or a virtual machine without a graphics card.
    pub fn small() -> Self {
        Self {
            endpoint: "http://127.0.0.1:11434".to_string(),
            model: "qwen3.5:4b".to_string(),
            understand_model: String::new(),
            explain_model: String::new(),
            code_model: String::new(),
            embedding_model: "nomic-embed-text".to_string(),
            context_tokens: 4096,
            timeout_secs: 180,
        }
    }

    /// For a graphics card with around 24 GB of memory.
    pub fn large() -> Self {
        Self {
            model: "qwen3.5:9b".to_string(),
            context_tokens: 16_384,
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
            timeout_secs: 60,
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
}

/// Paco talking and TalkOS listening are two switches, both off at first.
/// Nothing depends on either.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ChatSettings {
    /// Delete one chat without asking first. It can come back for a few
    /// seconds. Deleting all of them always asks.
    pub delete_without_asking: bool,
}

/// Running commands for the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CommandSettings {
    /// "more", "normal" or "less". Losing data, sending something out and
    /// commands that can't be judged ask in every case.
    pub ask: Asking,
    /// "never", "asked" or "always": when to show the commands that carried
    /// out a request.
    pub show: Showing,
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

/// What the user does in an ordinary terminal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalSettings {
    /// See commands and what they print, so nothing has to be copied. This
    /// stays in memory; only failed commands are written down.
    pub watch: bool,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self { watch: true }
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

const FILE_HEADER: &str = "\
# TalkOS settings. Every line is optional; delete one to get its default.
# The cloud key does not belong here: say \"use the cloud voice\" and paste it
# into the hidden box.

";

impl Settings {
    pub fn path() -> PathBuf {
        paths::config_dir().join("config.toml")
    }

    /// Read the settings. A file that cannot be read or understood is reported
    /// and never overwritten; the caller decides whether to go on with defaults.
    pub fn load() -> Result<Self, String> {
        let path = Self::path();
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text)
                .map_err(|e| format!("{} is not valid: {}", path.display(), e.message())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("cannot read {}: {}", path.display(), e)),
        }
    }

    /// Write the settings through a temporary file, so an interrupted save
    /// leaves the old ones intact.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        let dir = paths::config_dir();
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        paths::create_private_dir(&dir)
            .and_then(|()| {
                let temporary = dir.join(".config.toml.new");
                std::fs::write(&temporary, format!("{FILE_HEADER}{body}"))?;
                std::fs::rename(&temporary, &path)
            })
            .map_err(|e| format!("cannot save {}: {}", path.display(), e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_by_default() {
        let settings = Settings::default();
        assert_eq!(settings.ai.mode, AiMode::Local);
        assert!(!settings.cloud.share_personal_context);
        assert!(settings.files.indexed_folders.is_empty());
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let settings: Settings =
            toml::from_str("[ai]\nmode = \"auto\"\n[cloud]\nmodel = \"some-model\"\n").unwrap();
        assert_eq!(settings.ai.mode, AiMode::Auto);
        assert_eq!(settings.cloud.model, "some-model");
        assert_eq!(settings.local, LocalSettings::small());
        assert_eq!(settings.ai.max_answer_tokens, 512);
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
