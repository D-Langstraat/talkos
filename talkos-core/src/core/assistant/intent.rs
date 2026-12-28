//! What a person can ask TalkOS to do.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::cloud_voice::{KeyWish, VoiceWish};
use super::learned::Lesson;
use super::windows::Order;
use crate::core::desktop::preferences::{self, Ask};
use crate::core::desktop::{Level, PowerAction, SystemAction};
use crate::core::exec::consent::Asking;
use crate::core::files::find::Kind;
use crate::core::settings::{AiMode, Showing, Typos};
use crate::core::undo::PutBack;

/// A request in a form the assistant can act on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Intent {
    /// Open an application, folder, file or web address by name.
    Open(String),
    /// Find files by name, kind, age or size.
    FindFiles(FileRequest),
    /// Find files by what is written in them.
    SearchInFiles(String),
    /// Look through past conversations.
    SearchChats(String),
    System(SystemAction),
    /// A stick or a drive, by its name, before it is pulled out.
    TakeOut(String),
    /// What opens a kind of file, starts by itself, or hears.
    Default(super::defaults::Wish),
    /// Music, a film or a show by its name.
    Play(super::playing::Wish),
    /// A setting, changed by asking: "make the text bigger".
    Change(Ask),
    ShowWindows,
    /// Bring an open window to the front.
    ToWindow(String),
    /// "Minimize everything", "close Firefox", "put Files and Notes side by side"
    Windows(Order),
    /// "I want the screen bigger"
    Scale(Zoom),
    /// Settings back to how they were.
    PutBack(PutBack),
    /// "What settings did you change?"
    WhatYouChanged,
    Power(PowerAction),
    /// Start TalkOS again, leaving the computer running.
    RestartTalkos,
    Fact(Fact),
    Files(FileChange),
    /// A command line, typed as one.
    Command(String),
    /// A goal to reach at the command line, step by step.
    WorkOn(String),
    /// A known job at the command line: what it does and the command.
    Recipe {
        summary: String,
        command: String,
    },
    /// "What does this command do?"
    DescribeCommand(String),
    /// "What went wrong?"
    ExplainFailure,
    /// "Fix it."
    FixFailure,
    /// Explain a numbered result, a file, or whatever was last shown.
    Explain(What),
    /// A question about TalkOS itself, answered from its logs and code.
    InspectSelf(String),
    /// Something TalkOS should change about itself.
    ImproveSelf(String),
    UndoSelfChange,
    /// Something about the user to keep in mind.
    Learn(Lesson),
    WhatYouKnow,
    /// The list of what he got wrong.
    WhatFrustratedThem,
    /// Every place something about the user is kept.
    ShowStores,
    /// Paco out loud, on or off.
    Speak(bool),
    /// The microphone, on or off.
    Listen(bool),
    /// See what happens in the terminal, or not.
    WatchTerminal(bool),
    /// How often to ask before a change.
    Ask(Asking),
    /// What to do with a slip in a command that they type.
    Typos(Typos),
    /// Whether a kind of thing may happen without a question.
    Approve(Approval, bool),
    /// When to show the commands that ran.
    ShowCommands(Showing),
    /// "What settings can you change?"
    WhichSettings,
    /// "Show me what you ran."
    WhatYouRan,
    /// Delete all of it.
    Boxes(super::your_boxes::Page),
    /// Forget what matches these words; empty means everything.
    Forget(String),
    SetMode(AiMode),
    /// One question for the model in the cloud, whatever is set. Without
    /// words of its own it is the last one again.
    AskCloud(Option<String>),
    /// The cloud voice, or the one on this computer.
    Voice(VoiceWish),
    /// The user's key for the cloud.
    Key(KeyWish),
    WhatWasSent,
    ReadFolder(String),
    ForgetFolder(String),
    Calculate(String),
    Weather(super::weather::Ask),
    NewChat,
    Help,
    /// Every skill, with what to say for it.
    AllSkills,
    /// Those of one group.
    SkillsIn(String),
    /// "When did I install this OS?"
    Installed,
    /// Several requests in one sentence, in order.
    Several(Vec<Intent>),
}

/// How big everything on the screen is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Zoom {
    /// As big as things usually are on a screen with this many pixels.
    Suits,
    More,
    Less,
    /// 100, 125, 150 and so on.
    Percent(u32),
}

/// What to explain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum What {
    /// "explain 2"
    Result(usize),
    /// "explain that"
    Last,
    /// "what does the terminal say"
    Terminal,
    /// "explain notes.txt"
    File(String),
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FileRequest {
    pub words: Vec<String>,
    pub kind: Option<Kind>,
    /// Only what changed this recently.
    pub within: Option<Duration>,
    /// A folder to look in, as the user said it.
    pub folder: Option<String>,
    pub largest_first: bool,
}

/// Facts read from the running system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Fact {
    Time,
    Date,
    Battery,
    DiskSpace,
    /// What takes up room in a folder.
    FolderSize(String),
    Memory,
    Busy,
    /// Everything that runs right now.
    Running,
    /// What uses the most memory.
    Hungry,
    /// "Is anything wrong with my computer?"
    Health,
    Network,
    System,
    /// Rights, shell and kind of system: "am I the administrator?"
    Situation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FileChange {
    Copy {
        from: String,
        to: String,
        except: Option<String>,
    },
    /// A copy beside the first one, under another name.
    Duplicate {
        from: String,
        name: Option<String>,
    },
    Move {
        from: String,
        to: String,
    },
    /// Move to the trash.
    Trash {
        what: String,
        folder: Option<String>,
        /// Only what hasn't changed in this many days.
        older_than_days: Option<u64>,
    },
    MakeFolder {
        name: String,
        folder: Option<String>,
    },
    List(String),
}

/// One action a language model may choose, with how to describe it to the
/// model. The model fills in at most a target; it never writes an [`Intent`].
pub struct ModelAction {
    pub name: &'static str,
    pub help: &'static str,
}

/// Everything a model may pick from. "chat" means "just answer".
pub const MODEL_ACTIONS: &[ModelAction] = &[
    ModelAction {
        name: "chat",
        help: "answer or talk; use this unless the user wants something done on the computer",
    },
    ModelAction {
        name: "open",
        help: "open an app, folder, file or website; target = its name, or SITE in BROWSER",
    },
    ModelAction {
        name: "find_files",
        help: "find files by name; target = words in the name",
    },
    ModelAction {
        name: "search_in_files",
        help: "find files by their contents; target = the topic",
    },
    ModelAction {
        name: "search_chats",
        help: "recall earlier conversations; target = the topic",
    },
    ModelAction {
        name: "volume",
        help: "target = up, down, mute, unmute or a number 0-100",
    },
    ModelAction {
        name: "brightness",
        help: "target = up, down or a number 0-100",
    },
    ModelAction {
        name: "wifi",
        help: "target = on or off",
    },
    ModelAction {
        name: "bluetooth",
        help: "target = on or off",
    },
    ModelAction {
        name: "dark_mode",
        help: "target = on or off",
    },
    ModelAction {
        name: "do_not_disturb",
        help: "target = on or off",
    },
    ModelAction {
        name: "setting",
        help: "change how the desktop looks or behaves; target = NAME = VALUE, where VALUE is on, off, \
               bigger, smaller, normal, or a word or number that fits",
    },
    ModelAction {
        name: "screenshot",
        help: "take a picture of the screen",
    },
    ModelAction {
        name: "power",
        help: "target = shutdown, restart, sleep, lock or logout",
    },
    ModelAction {
        name: "disk_space",
        help: "how full the disk is",
    },
    ModelAction {
        name: "memory_use",
        help: "how much memory is in use",
    },
    ModelAction {
        name: "busy",
        help: "what is slowing the computer down",
    },
    ModelAction {
        name: "health",
        help: "whether anything is wrong with the computer",
    },
    ModelAction {
        name: "command",
        help: "anything else to do or find out on the computer; target = the goal in plain words",
    },
];

impl Intent {
    /// How to ask for this, when a few words can say all of it.
    pub fn in_words(&self) -> Option<String> {
        let on = |on: &bool| if *on { "on" } else { "off" };
        Some(match self {
            Intent::Open(what) => format!("open {what}"),
            Intent::System(action) => match action {
                SystemAction::Volume(Level::Up) => "turn the volume up".into(),
                SystemAction::Volume(Level::Down) => "turn the volume down".into(),
                SystemAction::Mute(true) => "mute the sound".into(),
                SystemAction::Mute(false) => "unmute the sound".into(),
                SystemAction::Brightness(Level::Up) => "make the screen brighter".into(),
                SystemAction::Brightness(Level::Down) => "dim the screen".into(),
                SystemAction::Wifi(way) => format!("turn wifi {}", on(way)),
                SystemAction::Bluetooth(way) => format!("turn bluetooth {}", on(way)),
                SystemAction::DarkMode(true) => "make everything dark".into(),
                SystemAction::DarkMode(false) => "make everything light".into(),
                SystemAction::NightLight(way) => format!("turn {} night light", on(way)),
                SystemAction::DoNotDisturb(way) => format!("turn {} do not disturb", on(way)),
                SystemAction::Screenshot => "take a screenshot".into(),
                SystemAction::Playing(true) => "play the music".into(),
                SystemAction::Playing(false) => "pause the music".into(),
                SystemAction::NextTrack => "next song".into(),
                SystemAction::PreviousTrack => "previous song".into(),
                _ => return None,
            },
            Intent::Power(PowerAction::Lock) => "lock the screen".into(),
            Intent::Voice(VoiceWish::Loud(Level::Up)) => "talk louder".into(),
            Intent::Voice(VoiceWish::Loud(Level::Down)) => "talk softer".into(),
            Intent::Voice(VoiceWish::Loud(Level::Set(to))) => format!("set your voice to {to}%"),
            Intent::Change(ask) => preferences::in_words(ask)?,
            _ => return None,
        })
    }

    /// Read a model's choice. `None` means it chose to talk, or chose
    /// something that makes no sense.
    pub fn from_model(action: &str, target: &str) -> Option<Intent> {
        let target = target.trim();
        let said = target.to_lowercase();
        let named = || (!target.is_empty()).then(|| target.to_string());
        let on = match said.as_str() {
            "on" | "true" | "enable" => Some(true),
            "off" | "false" | "disable" => Some(false),
            _ => None,
        };
        let level = match said.as_str() {
            "up" => Some(Level::Up),
            "down" => Some(Level::Down),
            number => number
                .trim_end_matches('%')
                .parse()
                .ok()
                .filter(|n| *n <= 100)
                .map(Level::Set),
        };
        let system = |action: Option<SystemAction>| action.map(Intent::System);
        match action.trim() {
            "open" => named().map(Intent::Open),
            "find_files" => named().map(|words| {
                Intent::FindFiles(FileRequest {
                    words: words.split_whitespace().map(str::to_string).collect(),
                    ..FileRequest::default()
                })
            }),
            "search_in_files" => named().map(Intent::SearchInFiles),
            "search_chats" => named().map(Intent::SearchChats),
            "volume" => match said.as_str() {
                "mute" => system(Some(SystemAction::Mute(true))),
                "unmute" => system(Some(SystemAction::Mute(false))),
                _ => system(level.map(SystemAction::Volume)),
            },
            "brightness" => system(level.map(SystemAction::Brightness)),
            "wifi" => system(on.map(SystemAction::Wifi)),
            "bluetooth" => system(on.map(SystemAction::Bluetooth)),
            "dark_mode" => system(on.map(SystemAction::DarkMode)),
            "do_not_disturb" => system(on.map(SystemAction::DoNotDisturb)),
            "setting" => preferences::from_model(target).map(Intent::Change),
            "screenshot" => system(Some(SystemAction::Screenshot)),
            "power" => match said.as_str() {
                "shutdown" => Some(PowerAction::ShutDown),
                "restart" => Some(PowerAction::Restart),
                "sleep" => Some(PowerAction::Sleep),
                "lock" => Some(PowerAction::Lock),
                "logout" => Some(PowerAction::LogOut),
                _ => None,
            }
            .map(Intent::Power),
            "disk_space" => Some(Intent::Fact(Fact::DiskSpace)),
            "memory_use" => Some(Intent::Fact(Fact::Memory)),
            "busy" => Some(Intent::Fact(Fact::Busy)),
            "health" => Some(Intent::Fact(Fact::Health)),
            "command" => named().map(Intent::WorkOn),
            _ => None,
        }
    }
}

/// What can be approved once and for all, each by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Approval {
    Files,
    Settings,
    /// Both of these.
    Changes,
    Deletes,
    ForGood,
}
