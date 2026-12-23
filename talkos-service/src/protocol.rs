//! What goes over the socket: one JSON object per line.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use talkos_core::core::assistant::{Progress, Reply};
use talkos_core::core::settings::AiMode;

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
}

/// Back from the service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromService {
    Hello { greeting: String, mode: AiMode },
    Progress(Progress),
    Reply(Box<Reply>),
}
