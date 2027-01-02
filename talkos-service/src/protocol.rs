//! What goes over the socket: one JSON object per line.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use talkos_core::core::assistant::asked_there::Here;
use talkos_core::core::assistant::get_model::Going;
use talkos_core::core::assistant::matches::Matches;
use talkos_core::core::assistant::menu::{Icon, Menu};
use talkos_core::core::assistant::said_at::Said;
use talkos_core::core::assistant::{Progress, Reply, Status};
use talkos_core::core::desktop::players::OnAir;
use talkos_core::core::exec::answers::Question;
use talkos_core::core::exec::journal::Record;
use talkos_core::core::keys::Secret;
use talkos_core::core::timers::Timer;
use talkos_core::core::what_he_read::Round;

impl ToService {
    /// Sent by a window that is only open. Nobody did anything.
    pub fn is_only_a_look(&self) -> bool {
        matches!(self, Self::Going | Self::ByTheWay)
    }
}

/// From a terminal or the window to the service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToService {
    /// Someone is here. Answered with [`FromService::Hello`].
    Hello {
        /// Where commands should run.
        cwd: Option<PathBuf>,
        /// Nobody will see the hello, so nothing in it counts as said.
        #[serde(default)]
        in_passing: bool,
    },
    /// What else there is to say with the hello, once he has looked around.
    /// Answered with [`FromService::ByTheWay`], and that can take a while.
    ByTheWay,
    Say(String),
    /// The run button beside a command that was typed before. Answered like
    /// something said.
    Again(String),
    /// Files and folders that were let go over TalkOS, by where they are.
    /// Answered like something said.
    Here(Vec<String>),
    /// Something said with pictures beside it, by where they are.
    With(Vec<String>, String),
    /// Typed into a hidden box. Answered like something said, and kept out of
    /// the chat and the logs.
    Secret(Secret),
    /// What can be set, and how it is now. Answered with
    /// [`FromService::Menu`].
    Menu,
    /// One of the sentences of the menu, picked there. Answered like
    /// something said, and kept out of the chat.
    Pick(String),
    /// The same with an answer for the chat, like a chat to open.
    Press(String),
    /// Typed into the line of the menu, with where that was.
    AskThere(Here, String),
    /// What the user has typed so far. Answered with
    /// [`FromService::Matches`], whatever else is going on.
    Typing(String),
    /// The same among the commands that ran before, and whether the clock counts
    /// to 24.
    Earlier(String, bool),
    /// What the model read for the answer with this number. Answered with
    /// [`FromService::WhatHeRead`], whatever else is going on.
    WhatHeRead(i64),
    /// The same into a new text file on the desktop. Answered with
    /// [`FromService::Saved`].
    SaveWhatHeRead(i64),
    /// A command ended in one of the user's terminals. Not answered.
    Saw(Record),
    /// A program that had the window ended.
    HadTheWindow(Record),
    /// How far is what is going on? Answered with [`FromService::Going`],
    /// whatever else is going on.
    Going,
    /// Said while something else runs. Answered with [`FromService::Aside`]
    /// right away.
    Aside(String),
    /// Stop what is running, for whoever started it. Not answered.
    Stop,
    /// A button beside a timer. Not answered.
    Timer(i64, OnTimer),
    /// A button beside what plays. Not answered.
    Player(OnPlayer),
    /// What a password opened is closed again.
    LockNow,
    /// What a running command asked for. Not answered. It goes straight to
    /// the command, and into no chat and no log.
    Answer {
        /// The number of the [`Question`].
        id: u64,
        text: Secret,
    },
}

/// The buttons beside a timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnTimer {
    Pause,
    GoOn,
    Stop,
    /// One more minute.
    More,
}

/// The buttons beside what plays without a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnPlayer {
    Pause,
    GoOn,
    Next,
    /// Only what this one plays. The rest of the computer goes on.
    Mute,
    Unmute,
    Quit,
}

/// Back from the service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromService {
    Hello {
        greeting: String,
        /// A few things worth saying now.
        suggestions: Vec<String>,
        /// The conversation so far: what was said, and the answer.
        #[serde(default)]
        so_far: Vec<Said>,
        status: Status,
        /// Which version speaks. Empty before 0.4.0.
        #[serde(default)]
        version: String,
        /// There is something in the greeting that has to be seen.
        #[serde(default)]
        news: bool,
        /// There may be more to say, for whoever asks with
        /// [`ToService::ByTheWay`].
        #[serde(default)]
        more: bool,
    },
    /// Nothing when there is nothing, or when somebody said something first.
    /// With what is worth saying to it.
    ByTheWay(Option<(String, Vec<String>)>),
    Progress(Progress),
    Matches(Matches),
    Menu(Menu),
    Going {
        /// The command that someone waits for.
        job: Option<Going>,
        /// The model that is on its way here.
        download: Option<Going>,
        /// What the command waits for.
        #[serde(default)]
        question: Option<Box<Question>>,
        /// What counts down, runs or rings.
        #[serde(default)]
        timers: Vec<Timer>,
        /// What plays while its window is out of sight.
        #[serde(default)]
        on_air: Option<OnAir>,
        /// Pictures that stand beside the time, as things are now.
        #[serde(default)]
        beside: Vec<Icon>,
        /// For so many seconds one click is enough for the administrator's
        /// work.
        #[serde(default)]
        open_for: Option<u64>,
    },
    /// How things are set now, sent just before each reply.
    Status(Status),
    Reply(Box<Reply>),
    /// Round by round. Nothing when it isn't kept any more.
    WhatHeRead(Vec<Round>),
    /// Where the file is, or why there is none.
    Saved(Result<String, String>),
    /// Nothing when it isn't about what runs, so it has to wait.
    Aside(Option<Box<Reply>>),
}
