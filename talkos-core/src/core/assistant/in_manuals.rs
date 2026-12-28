//! "What are recommended firewall settings?", "how do I print on both sides?"
//!
//! The help and the manuals on this computer are read before the web is
//! asked: they fit the versions that are installed, and nothing of the
//! question leaves the computer. The answer says which page it is from.

use std::path::PathBuf;

use super::brain::{json_in, Carries, Question, Task};
use super::engine::{asks_how, Assistant, OnProgress};
use super::front;
use super::looked_up::is_said_in;
use super::reply::{Progress, Reply};
use crate::core::ai_router::LlmChatMessage;
use crate::core::manual::{self, Found, Kind, Shelf};
use crate::core::semantic_search::meaning::Embedder;
use crate::t;

/// Pages the model gets to read for one question.
const PAGES: usize = 3;
/// Pages that get their meaning read in one quiet moment.
const AT_A_TIME: usize = 32;

/// Where the pages are, and where the index of them is.
#[derive(Debug, Clone)]
pub struct Manuals {
    share: PathBuf,
    packages: PathBuf,
    index: PathBuf,
}

impl Manuals {
    pub fn usual() -> Self {
        Self::at(
            "/usr/share".into(),
            "/var/lib/dpkg/status".into(),
            crate::core::stores::at("manuals.db"),
        )
    }

    pub fn at(share: PathBuf, packages: PathBuf, index: PathBuf) -> Self {
        Self {
            share,
            packages,
            index,
        }
    }

    fn folders(&self) -> Vec<PathBuf> {
        manual::folders(&self.share, &self.packages)
    }

    /// The index, in line with what is installed now.
    fn open(&self, goes_on: &dyn Fn() -> bool) -> Result<Shelf, String> {
        let folders = self.folders();
        let mut shelf = Shelf::open(&self.index)?;
        if shelf.is_behind(&folders) {
            shelf.update(&folders, goes_on)?;
        }
        Ok(shelf)
    }

    /// One quiet moment of reading. Returns whether there is more to do.
    pub fn read_on(&self, model: Option<&dyn Embedder>) -> Result<bool, String> {
        use crate::core::exec::runner::gives_way;
        let mut shelf = self.open(&|| !gives_way())?;
        if shelf.is_behind(&self.folders()) {
            return Ok(true);
        }
        match model {
            Some(model) if !gives_way() => Ok(shelf.learn(model, AT_A_TIME)? > 0),
            _ => Ok(false),
        }
    }
}

/// How a page is opened: the help in its own app, a manual in the terminal.
fn opens(found: &Found) -> Option<String> {
    let name = found.path.file_name()?.to_str()?;
    match found.kind {
        Kind::Help => {
            let book = found.path.parent()?.file_name()?.to_str()?;
            Some(format!(
                "gio open help:{book}/{}",
                name.strip_suffix(".page")?
            ))
        }
        Kind::Man => {
            let (name, section) = name.trim_end_matches(".gz").rsplit_once('.')?;
            Some(format!("man {section} {name}"))
        }
        Kind::Package | Kind::Notes | Kind::Setting => None,
    }
}

fn source(found: &Found) -> String {
    match found.kind {
        Kind::Help => t!("in_manuals.from_the_help", title = found.page),
        Kind::Man => t!("in_manuals.from_the_manual", title = found.page),
        Kind::Package => t!("in_manuals.from_the_package", title = found.page),
        Kind::Notes => t!("in_manuals.from_the_notes", title = found.page),
        Kind::Setting => t!("in_manuals.from_a_setting", title = found.part),
    }
}

/// Whether an answer could stand in a manual: how something is done, what a
/// thing is, or what is best. Not how this computer is now.
pub(super) fn may_be_in_them(text: &str) -> bool {
    let low = text.trim().to_lowercase().replace('\'', "");
    let begins = |starts: &[&str]| starts.iter().any(|start| low.starts_with(start));
    let what = begins(&[
        "what is a ",
        "what is an ",
        "whats a ",
        "whats an ",
        "what are ",
        "what does ",
        "what do ",
    ]);
    // "What command" wants the command, and that is made for this computer.
    let how = asks_how(text) && !low.contains(" command ");
    front::asks_for_advice(text) || how || what
}

/// As close as this, a page of the help is about what they said.
const ABOUT_IT: f32 = 0.67;

impl Assistant {
    /// "My prints come out with streaks" is no question, and there is a page
    /// about it all the same. Small talk lies further from every page.
    pub(super) fn help_with(&mut self, text: &str, progress: OnProgress) -> Option<Reply> {
        let shelf = self.parts.manuals.open(&|| true).ok()?;
        let found = shelf.ask(text, self.parts.embedder.as_deref(), PAGES);
        drop(shelf);
        let close = |page: &Found| page.fits && page.kind == Kind::Help && page.alike >= ABOUT_IT;
        if !found.iter().any(close) {
            return None;
        }
        self.ask_the_manuals(text, progress)
    }

    /// An answer out of the pages on this computer, or `None` when none of
    /// them says it.
    pub(super) fn ask_the_manuals(
        &mut self,
        question: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        // Once is enough for a question that no page answers.
        if self.not_in_manuals.as_deref() == Some(question) {
            return None;
        }
        self.not_in_manuals = Some(question.to_string());
        let shelf = match self.parts.manuals.open(&|| true) {
            Ok(shelf) => shelf,
            Err(e) => {
                self.log("WARN", &format!("the manuals can't be read: {e}"));
                return None;
            }
        };
        let found = shelf.ask(question, self.parts.embedder.as_deref(), PAGES);
        let first = found.iter().find(|page| page.fits)?;
        progress(Progress::Doing(t!(
            "in_manuals.reading",
            title = first.page
        )));
        let pages: Vec<String> = found
            .iter()
            .enumerate()
            .map(|(at, page)| {
                let title = match page.part.is_empty() {
                    true => page.page.clone(),
                    false => format!("{}, {}", page.page, page.part),
                };
                let nth = at + 1;
                t!(
                    "in_manuals.a_page",
                    nth = nth,
                    title = title,
                    text = page.text
                )
            })
            .collect();
        let whole = Question {
            task: Task::Explain,
            messages: vec![
                LlmChatMessage::new("system", t!("in_manuals.how_to_read")),
                LlmChatMessage::new(
                    "user",
                    t!(
                        "in_manuals.the_question",
                        pages = pages.join("\n"),
                        question = question
                    ),
                ),
            ],
            schema: Some(serde_json::json!({
                "type": "object",
                "properties": {
                    "page": { "type": "integer" },
                    "answer": { "type": "string" }
                },
                "required": ["page", "answer"]
            })),
            max_tokens: Some(320),
            ..Question::with(Carries::OnlyTheirWords)
        };
        let said = self.brain.ask_once(&whole, false, &mut |_| {}).ok()?;
        let said = json_in(&said.text);
        let nth = said["page"].as_u64()? as usize;
        let page = found.get(nth.checked_sub(1)?)?;
        let answer = said["answer"].as_str().unwrap_or_default().trim();
        if answer.is_empty() {
            return None;
        }
        // The names and numbers of an answer stand on a page, or it is made up.
        let there: Vec<&str> = found.iter().map(|page| page.text.as_str()).collect();
        if !is_said_in(answer, &there.join("\n"), question) {
            self.log("WARN", "not what the manual says, not said");
            return None;
        }
        let mut reply = Reply::say(answer).credit(source(page)).for_anyone();
        if let Some(opens) = opens(page) {
            reply = reply.choice(t!("in_manuals.open_the_page"), opens);
        }
        self.not_in_manuals = None;
        Some(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_opens_where_it_belongs() {
        let found = |path: &str, kind: Kind| Found {
            path: path.into(),
            kind,
            page: String::new(),
            part: String::new(),
            text: String::new(),
            far: 0.0,
            fits: true,
            alike: 1.0,
        };
        for (path, kind, says) in [
            (
                "/usr/share/help/C/gnome-help/power.page",
                Kind::Help,
                "gio open help:gnome-help/power",
            ),
            ("/usr/share/man/man8/ufw.8.gz", Kind::Man, "man 8 ufw"),
            ("/usr/share/man/man5/a.conf.5.gz", Kind::Man, "man 5 a.conf"),
        ] {
            assert_eq!(opens(&found(path, kind)).as_deref(), Some(says));
        }
    }
}
