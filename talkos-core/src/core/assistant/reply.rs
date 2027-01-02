//! What the assistant says back.

use super::brain::Source;
use super::chats::ChatLine;
use super::said_at::Said;
use crate::t;
use serde::{Deserialize, Serialize};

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

/// A word in an answer that can be pressed. Only TalkOS makes one: what a
/// model or a page writes stays plain text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// The words as they stand in the text, the last time they do.
    pub words: String,
    /// What pressing them means, as if the user had typed it.
    pub say: String,
}

/// A page on the web that an answer rests on. The window shows it as one small
/// line that can be pressed.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FromWhere {
    /// "wikipedia.org"
    pub host: String,
    pub title: String,
    pub address: String,
}

/// "wikipedia.org +2"
pub fn from_in_short(all: &[FromWhere]) -> Option<String> {
    let first = all.first()?.host.clone();
    Some(match all.len() {
        1 => first,
        more => format!("{first} +{}", more - 1),
    })
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Reply {
    pub text: String,
    /// Exact text to show as it is: command output, a preview, a change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// All of it, when `details` has only the end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_details: Option<String>,
    /// The answer says it all, and `details` is only how it got there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folded: bool,
    /// Where the answer comes from, such as a file and lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
    /// One small line below the answer that says where it is from: a page on
    /// the web, or only a memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit: Option<String>,
    /// What changed with it, in a line of our own below the answer: "Shutdown:
    /// today at 6:00 PM". The code writes it, so the time is always the real one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<String>,
    /// Pages on the web that it rests on, the first one first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from_where: Vec<FromWhere>,
    /// Shown small in the answer. A press opens one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<InSight>,
    /// The command that ran, when that isn't quite what was typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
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
    /// What stood on the button of the answer before this one that they took.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took: Option<String>,
    /// For the clipboard. Only a window can put it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    /// Skills that were used for it, and what came out. The next question may
    /// be about that.
    #[serde(skip)]
    pub used: Vec<super::with_tools::Used>,
    /// The number under which what the model read for it is kept. None when no
    /// model was asked, or when nothing of it may be kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<i64>,
    /// It was that way before, so nothing shows that this is what they meant.
    #[serde(skip)]
    pub so_already: bool,
    /// What a voice says in place of the text: the result in everyday words,
    /// where the text only points at what is on the screen.
    #[serde(skip)]
    pub aloud: Option<String>,
    /// What is enough to say when the change is in plain sight.
    #[serde(skip)]
    pub word: Option<String>,
    pub source: Source,
    pub took_ms: u64,
    /// The request was carried out or answered.
    pub ok: bool,
    /// The assistant waits for a yes or no.
    #[serde(default)]
    pub asks: bool,
    /// One key with the number of a button picks it. For any other question a
    /// number may be the start of the answer.
    #[serde(default)]
    pub by_key: bool,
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
    /// What he keeps about the person. They read it from him, and it goes to
    /// no cloud before they said so.
    #[serde(skip)]
    pub about_them: bool,
    /// Something opened, so a window over it can get out of the way.
    #[serde(default)]
    pub step_aside: bool,
    /// The menu behind the time comes with it, at the part with this name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub menu: Option<String>,
    /// A program that draws takes the whole window until it ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<OnScreen>,
}

/// What the window starts itself, because only there can it be drawn. The line
/// went through every check before it got in here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnScreen {
    pub name: String,
    pub line: String,
    /// The same as it was typed.
    #[serde(default)]
    pub typed: Option<String>,
    pub folder: std::path::PathBuf,
}

/// A picture on this computer that can be seen in an answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InSight {
    pub path: String,
    /// What is on it, for whoever hears it instead.
    pub what: String,
}

impl Reply {
    pub fn say(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ok: true,
            ..Self::default()
        }
    }

    /// Nothing had to be done for it.
    pub fn so_already(text: impl Into<String>) -> Self {
        Self {
            so_already: true,
            ..Self::say(text)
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

    /// "Did you mean this?", with what it may have been on buttons.
    pub fn did_you_mean(text: impl Into<String>) -> Self {
        Self {
            by_key: true,
            ..Self::ask_back(text)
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

    /// Two things done, one after the other, told in one answer.
    pub(super) fn and_then(mut self, next: Self) -> Self {
        self.text = [self.text.as_str(), next.text.as_str()].join("\n");
        self.asks |= next.asks;
        self.ok &= next.ok;
        self.choices = next.choices;
        self.details = match (self.details.take(), next.details) {
            (Some(one), Some(other)) => Some([one, other].join("\n\n")),
            (one, other) => one.or(other),
        };
        self
    }

    pub fn details(mut self, details: impl Into<String>) -> Self {
        let details = details.into();
        self.details = (!details.trim().is_empty()).then_some(details);
        self
    }

    /// The last lines of it, and the rest one press away.
    pub fn details_from_the_end(self, all: &str, lines: usize) -> Self {
        /// What a window can still draw without a stop.
        const MOST: usize = 2_000;
        let short = super::engine::last_lines(all, lines);
        let has_more = all.trim_end().lines().count() > lines;
        Self {
            all_details: has_more.then(|| super::engine::last_lines(all, MOST)),
            ..self.details(short)
        }
    }

    pub fn evidence(mut self, evidence: Vec<String>) -> Self {
        self.evidence = evidence;
        self
    }

    pub fn credit(mut self, credit: impl Into<String>) -> Self {
        self.credit = Some(credit.into());
        self
    }

    /// The answer and where it is from, for a chat that is kept.
    pub fn with_its_credit(&self) -> String {
        match &self.credit {
            Some(credit) => format!("{}\n\n{credit}", self.text.trim_end()),
            None => self.text.clone(),
        }
    }

    pub fn choice(mut self, label: impl Into<String>, say: impl Into<String>) -> Self {
        self.choices.push(Choice::new(label, say));
        self
    }

    /// The last `words` in the text can be pressed.
    pub fn link(mut self, words: impl Into<String>, say: impl Into<String>) -> Self {
        let (words, say) = (words.into(), say.into());
        debug_assert!(self.text.contains(&words));
        self.links.push(Link { words, say });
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
