// ============================================================================
// File: talkos-core/src/core/assistant/intent.rs
// Module: Intents (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What a person can ask TalkOS to do, as one type. Rules or a model turn a
// sentence into an `Intent`, and the engine carries it out.
//
//   - A model can only choose from a short list of actions (`from_model`).
//     The rules can make every intent.
//   - Limit: many wishes have their own type in the file that reads them, and
//     never become an `Intent`.
// ============================================================================

use serde::{Deserialize, Serialize};
use std::time::Duration;

use super::cloud_voice::{KeyWish, VoiceWish};
use super::learned::Lesson;
use super::search_key::SearchWish;
use super::windows::Order;
use crate::core::desktop::preferences::{self, Ask};
use crate::core::desktop::{Level, PowerAction, SystemAction};
use crate::core::exec::consent::Asking;
use crate::core::files::find::Kind;
use crate::core::settings::{AiMode, Showing, Typos};
use crate::core::undo::PutBack;

// ============================================================================
// Public API: Requests
// ============================================================================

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
    /// Something about the computer itself: volume, wifi, screenshots.
    System(SystemAction),
    /// A stick or a drive, by its name, before it is pulled out.
    TakeOut(String),
    /// What opens a kind of file, starts by itself, or hears.
    Default(super::defaults::Wish),
    /// Music, a film or a show by its name.
    Play(super::playing::Wish),
    /// A setting, changed by asking: "make the text bigger".
    Change(Ask),
    /// Which windows are open.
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
    /// Lock, sleep, restart and the like.
    Power(PowerAction),
    /// Start TalkOS again, leaving the computer running.
    RestartTalkos,
    /// A fact about this computer: the time, the battery, the room on the disk.
    Fact(Fact),
    /// A change to files and folders.
    Files(FileChange),
    /// A command line, typed as one.
    Command(String),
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
    /// Take back a change that TalkOS made to itself.
    UndoSelfChange,
    /// Something about the user to keep in mind.
    Learn(Lesson),
    /// What Paco remembers about the user.
    WhatYouKnow,
    /// The list of what he got wrong.
    WhatFrustratedThem,
    /// How much is kept of what he got to read for his answers.
    WhatHeRead(super::window::Wish),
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
    /// The page to delete or to export what TalkOS keeps about the user.
    Boxes(super::your_boxes::Page),
    /// Forget what matches these words; empty means everything.
    Forget(String),
    /// Which AI may answer: the one here, the one in the cloud, or the cloud
    /// only when the one here can't.
    SetMode(AiMode),
    /// One question for the model in the cloud, whatever is set. Without
    /// words of its own it is the last one again.
    AskCloud(Option<String>),
    /// The cloud voice, or the one on this computer.
    Voice(VoiceWish),
    /// The user's key for the cloud.
    Key(KeyWish),
    /// The key to search the web with.
    SearchKey(SearchWish),
    /// What went out to the cloud.
    WhatWasSent,
    /// Read a folder, so that questions about its files can be answered.
    ReadFolder(String),
    /// Forget what was read of a folder.
    ForgetFolder(String),
    Calculate(String),
    Weather(super::weather::Ask),
    /// Start a new chat.
    NewChat,
    /// What Paco can do.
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

/// Which files to look for. What is empty or None doesn't narrow it down.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FileRequest {
    /// Words from the name.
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

/// A change to files. The names are as the user said them, and are looked up
/// later.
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
    /// No change: only show what is in a folder.
    List(String),
}

// ============================================================================
// Integration Points: Models and Words
// ============================================================================

impl Intent {
    /// Reads a model's choice, given as the name of an action and what it is for.
    /// None means it chose to talk, or chose something that makes no sense.
    pub fn from_model(action: &str, target: &str) -> Option<Intent> {
        let target = target.trim();
        let said = target.to_lowercase();
        let named = || (!target.is_empty()).then(|| target.to_string());
        // The target can be a switch or a level. Both are read here, and each
        // action below takes the one that it needs.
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
            _ => None,
        }
    }

    /// Returns how to ask for this, when a few words can say all of it. None for
    /// everything else.
    pub fn in_words(&self) -> Option<String> {
        let on = |on: &bool| if *on { "on" } else { "off" };
        Some(match self {
            Intent::Open(what) => format!("open {what}"),
            Intent::System(action) => match action {
                SystemAction::Volume(Level::Up) => "turn the volume up".into(),
                SystemAction::Volume(Level::Down) => "turn the volume down".into(),
                SystemAction::Volume(Level::Set(to)) => format!("set the volume to {to}%"),
                SystemAction::Brightness(Level::Set(to)) => format!("set the brightness to {to}%"),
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
}

// ============================================================================
// Public API: Approvals
// ============================================================================

/// What can be approved once and for all, each by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Approval {
    /// Changes to files.
    Files,
    /// Changes to settings.
    Settings,
    /// Files and settings, both of these.
    Changes,
    /// Moving things to the trash.
    Deletes,
    /// Deleting for good.
    ForGood,
}

// END OF FILE
