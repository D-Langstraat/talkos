// ============================================================================
// File: talkos-overlay/src/what_he_read.rs
// Module: What He Read (the small button under an answer)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Under each answer of a model stands a small button. It folds open, right in
// the chat, and shows exactly what the model got to read for that answer.
//
//   - Why: when an answer is odd, the reason is nearly always in what he read.
//     Nobody should have to guess what that was.
//   - Every section has its name and its size, and a press opens its text.
//   - The place for older chats stands there empty, so that nobody wonders
//     whether something came along from them.
//   - It comes from the service when it is asked for, never before: most
//     answers are never looked into.
//   - "Save to a file" writes it to the desktop. Nothing is saved by itself.
// ============================================================================

use iced::widget::{column, container, row, space};
use iced::{Element, Fill, Padding, Task};
use talkos_core::core::assistant::window::{name_of, size_of, title_of};
use talkos_core::core::paths;
use talkos_core::core::what_he_read::{Round, Section};
use talkos_core::t;
use talkos_service::client::Client;

use crate::look::{self, text};
use crate::{in_background, inset, small_button, Message};

// ============================================================================
// Public API
// ============================================================================

/// What happens with it: a press, or something that came back.
#[derive(Debug, Clone)]
pub enum Step {
    /// The button under the answer with this number.
    Fold(i64),
    /// What was read for it, from the service.
    Came(i64, Vec<Round>),
    /// A section, by its round and its place in that round.
    Section(usize, usize),
    Save,
    /// Where the file is, or why there is none.
    Saved(i64, Result<String, String>),
}

/// The one answer that is being looked into. Another one closes it.
#[derive(Debug, Default)]
pub struct Opened {
    id: Option<i64>,
    /// Nothing until it has come.
    rounds: Option<Vec<Round>>,
    /// The sections whose text stands there.
    unfolded: Vec<(usize, usize)>,
    /// What there is to say about the file.
    saved: Option<String>,
}

impl Opened {
    /// Does what a press asks for, and takes in what comes back.
    pub fn take(&mut self, step: Step) -> Task<Message> {
        match step {
            Step::Fold(id) if self.id == Some(id) => *self = Self::default(),
            Step::Fold(id) => {
                *self = Self {
                    id: Some(id),
                    ..Self::default()
                };
                return in_background(move |send| {
                    let found = Client::what_he_read(&paths::socket_path(), id);
                    // No answer looks the same as one that isn't kept any more.
                    send(Message::Read(Step::Came(id, found.unwrap_or_default())));
                });
            }
            Step::Came(id, rounds) if self.id == Some(id) => self.rounds = Some(rounds),
            Step::Section(nth, place) => {
                let one = (nth, place);
                match self.unfolded.iter().position(|open| *open == one) {
                    Some(at) => drop(self.unfolded.remove(at)),
                    None => self.unfolded.push(one),
                }
            }
            Step::Save => {
                let Some(id) = self.id else {
                    return Task::none();
                };
                return in_background(move |send| {
                    let saved = Client::save_what_he_read(&paths::socket_path(), id);
                    send(Message::Read(Step::Saved(id, saved)));
                });
            }
            Step::Saved(id, saved) if self.id == Some(id) => {
                self.saved = Some(match saved {
                    Ok(place) => t!("what_he_read.saved", place = place),
                    Err(why) => why,
                });
            }
            // It is about an answer that was folded again meanwhile.
            Step::Came(..) | Step::Saved(..) => {}
        }
        Task::none()
    }

    /// Draws the button for the answer with this number, and below it what was
    /// read when it is open. Without a number nothing was kept, and there is
    /// no button.
    pub fn view(&self, id: Option<i64>) -> Option<Element<'_, Message>> {
        let id = id?;
        let open = self.id == Some(id);
        let says = match open {
            true => t!("what_he_read.fold"),
            false => t!("what_he_read.button"),
        };
        let button = press(says, Step::Fold(id));
        let inside = open.then(|| self.inside());
        Some(column![button].push(inside).spacing(8).into())
    }

    /// All rounds in order, and the way into a file.
    fn inside(&self) -> Element<'_, Message> {
        let Some(rounds) = &self.rounds else {
            return faint("…".to_string());
        };
        if rounds.is_empty() {
            return faint(t!("what_he_read.gone").to_string());
        }
        let many = rounds.len();
        let each = rounds.iter().enumerate();
        let each = each.map(|(nth, round)| self.round(nth, many, round));
        let save = row![press(t!("what_he_read.save"), Step::Save)]
            .push(self.saved.clone().map(faint))
            .spacing(10)
            .align_y(iced::Center);
        let all = column(each).spacing(16).push(save);
        container(all).padding(12).width(Fill).style(inset).into()
    }

    /// One time that the model was asked: how full his window was, and what
    /// was in it from top to bottom.
    fn round<'a>(&'a self, nth: usize, of: usize, round: &'a Round) -> Element<'a, Message> {
        let title = text(title_of(round, nth + 1, of))
            .size(13)
            .color(look::ink());
        let sections = round.sections.iter().enumerate().map(|(place, section)| {
            let open = self.unfolded.contains(&(nth, place));
            section_line(section, (nth, place), open)
        });
        column![title].extend(sections).spacing(6).into()
    }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// The name of a section and its size. A press shows its exact text. What is
/// empty has nothing to open.
fn section_line(section: &Section, at: (usize, usize), open: bool) -> Element<'_, Message> {
    let name = name_of(section.kind);
    let size = faint(size_of(section));
    let name: Element<'_, Message> = match section.text.is_empty() {
        true => container(text(name).size(12).color(look::faint()))
            .padding(Padding::from([3, 9]))
            .into(),
        false => press(name, Step::Section(at.0, at.1)),
    };
    let line = row![name, size].spacing(10).align_y(iced::Center);
    let exact = (open && !section.text.is_empty()).then(|| {
        // The empty lines around it are in there too, but show nothing.
        let words = text(section.text.trim_matches('\n'))
            .size(12)
            .font(look::code())
            .color(look::ink());
        container(words).padding(Padding::from([4, 9])).width(Fill)
    });
    column![line].push(exact).spacing(4).into()
}

/// A small button like the others in the chat.
fn press(says: &str, step: Step) -> Element<'static, Message> {
    if says.is_empty() {
        return space().into();
    }
    small_button(look::word(says).to_string(), Message::Read(step))
}

/// Something small to read beside the rest.
fn faint(says: String) -> Element<'static, Message> {
    text(says).size(12).color(look::faint()).into()
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use talkos_core::core::what_he_read::Kind;

    /// One round with a section that has words and one that is empty.
    fn rounds() -> Vec<Round> {
        let section = |kind, words: &str, tokens| Section {
            kind,
            text: words.to_string(),
            tokens,
        };
        vec![Round {
            who: "a model".into(),
            read: Some(12),
            room: Some(100),
            sections: vec![
                section(Kind::Line, "how deep is the lake", 12),
                section(Kind::OlderChats, "", 0),
            ],
        }]
    }

    #[test]
    fn a_press_opens_it_and_another_one_folds_it() {
        let mut opened = Opened::default();
        let _ = opened.take(Step::Fold(7));
        assert!(opened.id == Some(7) && opened.rounds.is_none());
        let _ = opened.take(Step::Came(7, rounds()));
        assert!(opened.rounds.is_some());
        let _ = opened.take(Step::Section(0, 0));
        assert_eq!(opened.unfolded, [(0, 0)]);
        let _ = opened.take(Step::Section(0, 0));
        assert!(opened.unfolded.is_empty());
        let _ = opened.take(Step::Fold(7));
        assert!(opened.id.is_none() && opened.rounds.is_none());
    }

    #[test]
    fn what_comes_late_never_lands_under_another_answer() {
        let mut opened = Opened::default();
        let _ = opened.take(Step::Fold(7));
        let _ = opened.take(Step::Fold(8));
        let _ = opened.take(Step::Came(7, rounds()));
        let _ = opened.take(Step::Saved(7, Ok("~/Desktop/one.txt".into())));
        assert!(opened.rounds.is_none() && opened.saved.is_none());
    }

    #[test]
    fn an_answer_without_a_number_has_no_button() {
        let opened = Opened::default();
        assert!(opened.view(None).is_none());
        assert!(opened.view(Some(3)).is_some());
    }
}

// END OF FILE
