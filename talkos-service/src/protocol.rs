//! What goes over the socket: one JSON object per line.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use talkos_core::core::assistant::matches::Matches;
use talkos_core::core::assistant::{Progress, Reply, Status};
use talkos_core::core::exec::journal::Record;

/// From a terminal or the window to the service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToService {
    /// Someone is here. Answered with [`FromService::Hello`].
    Hello {
        /// Where commands should run.
        cwd: Option<PathBuf>,
    },
    Say(String),
    /// What the user has typed so far. Answered with
    /// [`FromService::Matches`], whatever else is going on.
    Typing(String),
    /// A command ended in one of the user's terminals. Not answered.
    Saw(Record),
    /// Stop what is running, for whoever started it. Not answered.
    Stop,
}

/// Back from the service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromService {
    Hello {
        greeting: String,
        /// A few things worth saying now.
        suggestions: Vec<String>,
        status: Status,
    },
    Progress(Progress),
    Matches(Matches),
    /// How things are set now, sent just before each reply.
    Status(Status),
    Reply(Box<Reply>),
}
