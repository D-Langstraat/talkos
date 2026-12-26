//! What the assistant says back.

use crate::t;
use serde::{Deserialize, Serialize};

use super::brain::Source;
use super::chats::ChatLine;
use super::said_at::Said;

/// Something the user can pick instead of typing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    /// What picking it means, as if the user had typed it.
    pub say: String,
}

impl Choice {
    pub fn new(label: impl Into<String>, say: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            say: say.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Reply {
    pub text: String,
    /// Exact text to show as it is: command output, a preview, a change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// Where the answer comes from, such as a file and lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
    /// The command that ran, when that isn't quite what was typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    /// Chats to open or delete, in a list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chats: Vec<ChatLine>,
    /// A whole conversation, in place of what is in the window: what was said,
    /// and the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub talk: Option<Vec<Said>>,
    /// What was typed is a command, so it can run again.
    #[serde(default)]
    pub to_bash: bool,
    /// For the clipboard. Only a window can put it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    /// What a voice says in place of the text: the result in everyday words,
    /// where the text only points at what is on the screen.
    #[serde(skip)]
    pub aloud: Option<String>,
    pub source: Source,
    pub took_ms: u64,
    /// The request was carried out or answered.
    pub ok: bool,
    /// The assistant waits for a yes or no.
    #[serde(default)]
    pub asks: bool,
    /// What it asks about can't be undone, so no answer stands out.
    #[serde(default)]
    pub careful: bool,
    /// It understood the request and found nothing, so it may have
    /// misunderstood. Someone else may have a better idea.
    #[serde(skip)]
    pub missed: bool,
    /// A box for something that must not be seen, with this on it. What is
    /// typed there never becomes part of the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
    /// Whether it holds something of the user's own: a file's name, a list,
    /// a fact, what a command printed. Not known counts as yes.
    #[serde(skip)]
    pub anyones: bool,
    /// Something opened, so a window over it can get out of the way.
    #[serde(default)]
    pub step_aside: bool,
    /// The menu behind the time comes with it, at the part with this name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub menu: Option<String>,
}

impl Reply {
    pub fn say(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ok: true,
            ..Self::default()
        }
    }

    /// It didn't work, and this says why.
    pub fn sorry(text: impl Into<String>) -> Self {
        Self {
            ok: false,
            ..Self::say(text)
        }
    }

    /// Nothing by that name, as far as I looked.
    pub fn missed(text: impl Into<String>) -> Self {
        Self {
            missed: true,
            ..Self::sorry(text)
        }
    }

    /// A question that takes an answer in words.
    pub fn ask_back(text: impl Into<String>) -> Self {
        Self {
            asks: true,
            ..Self::say(text)
        }
    }

    /// A question that a yes or a no settles.
    pub fn ask(text: impl Into<String>, yes: &str) -> Self {
        // What the button says for them has to count as a yes when it comes.
        let counts = super::engine::confirmation(yes).is_some();
        debug_assert!(counts || !yes.to_lowercase().starts_with("yes"));
        Self {
            asks: true,
            choices: vec![
                Choice::new(t!("reply.yes"), yes),
                Choice::new(t!("reply.no"), "no"),
            ],
            ..Self::say(text)
        }
    }

    pub fn details(mut self, details: impl Into<String>) -> Self {
        let details = details.into();
        self.details = (!details.trim().is_empty()).then_some(details);
        self
    }

    pub fn evidence(mut self, evidence: Vec<String>) -> Self {
        self.evidence = evidence;
        self
    }

    pub fn choice(mut self, label: impl Into<String>, say: impl Into<String>) -> Self {
        self.choices.push(Choice::new(label, say));
        self
    }

    /// Only where it would do something.
    pub fn choice_if(self, does: bool, label: impl Into<String>, say: impl Into<String>) -> Self {
        match does {
            true => self.choice(label, say),
            false => self,
        }
    }

    /// Nothing of the user's own is in it.
    pub fn for_anyone(mut self) -> Self {
        self.anyones = true;
        self
    }

    pub fn stepping_aside(mut self) -> Self {
        self.step_aside = true;
        self
    }
}

/// What happens while an answer is on its way.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Progress {
    /// What the assistant is doing right now.
    Doing(String),
    /// The next piece of an answer.
    Text(String),
}
