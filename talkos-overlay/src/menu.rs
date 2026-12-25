//! The menu behind the time: every setting, how it is now, and a press to
//! change it. What there is comes from the service.

use iced::widget::{button, column, container, row, scrollable, slider, space, stack, Column, Row};
use iced::{border, Background, Color, Element, Fill, Padding, Size};
use talkos_core::t;

use talkos_core::core::assistant::menu::{Kind, Menu, Row as Setting, Section};

use super::look::{self, text};
use super::Message;

/// Narrower than this, the two halves stand below each other.
const TWO_HALVES: f32 = 900.0;
const WIDE: f32 = 1000.0;
/// What the pieces are high, to know how big the window has to be.
const ROW: f32 = 26.0;
const BETWEEN_ROWS: f32 = 10.0;
const BETWEEN_SECTIONS: f32 = 18.0;
const TITLE: f32 = 16.0;
/// The line with the buttons on top, the hint below, and what is around.
const AROUND: f32 = 60.0 + 38.0 + 32.0 + 6.0;

/// The menu while it is open.
#[derive(Debug, Clone, Default)]
pub struct Open {
    pub menu: Menu,
    /// Where the arrow keys are: which row, and which of its choices.
    pub at: Option<(usize, usize)>,
    /// What came back when it wasn't just done.
    pub says: Option<String>,
    /// The slider while it is held: which row, and where.
    pub held: Option<(usize, usize)>,
}

impl Open {
    pub fn new(menu: Menu) -> Self {
        Self {
            menu,
            ..Self::default()
        }
    }

    fn rows(&self) -> impl Iterator<Item = &Setting> {
        let others = self.menu.sections.iter().flat_map(|section| &section.rows);
        self.menu.computer.iter().chain(others)
    }

    fn row(&self, at: usize) -> Option<&Setting> {
        self.rows().nth(at)
    }

    /// Up and down go from setting to setting.
    pub fn step(&mut self, down: bool) {
        let last = self.rows().count().saturating_sub(1);
        let next = match self.at {
            None if down => 0,
            None => last,
            Some((row, _)) if down => (row + 1).min(last),
            Some((row, _)) => row.saturating_sub(1),
        };
        let choice = self.row(next).and_then(|row| row.now).unwrap_or(0);
        self.at = Some((next, choice));
    }

    /// Left and right go along the choices of one.
    pub fn along(&mut self, right: bool) {
        let Some((row, choice)) = self.at else {
            return;
        };
        let last = self.row(row).map_or(0, |row| row.choices.len() - 1);
        let next = match right {
            true => (choice + 1).min(last),
            false => choice.saturating_sub(1),
        };
        self.at = Some((row, next));
    }

    /// What Enter says. A switch goes to its other side.
    pub fn taken(&self) -> Option<String> {
        let (at, choice) = self.at?;
        let row = self.row(at)?;
        let choice = match row.kind {
            Kind::Switch if row.now == Some(choice) => 1 - choice,
            _ => choice,
        };
        Some(row.choices.get(choice)?.say.clone())
    }

    /// What the slider was let go at.
    pub fn slid(&self) -> Option<String> {
        let (row, held) = self.held?;
        let row = self.row(row)?;
        (row.now != Some(held)).then(|| row.choices.get(held).map(|c| c.say.clone()))?
    }

    /// Where the keys are leads to an answer, and not to a change.
    pub fn leads_out(&self) -> bool {
        let row = self.at.and_then(|(row, _)| self.row(row));
        row.is_some_and(|row| row.kind == Kind::Link)
    }

    /// Where the first half of the sections ends, so that the longer half is as
    /// short as it can be, and how high that one is.
    fn halves(&self) -> (usize, f32) {
        let high = |sections: &[Section]| -> f32 {
            let each = sections.iter().map(|section| {
                #[allow(clippy::cast_precision_loss)]
                let rows = section.rows.len() as f32;
                TITLE + rows * (ROW + BETWEEN_ROWS) + BETWEEN_SECTIONS
            });
            (each.sum::<f32>() - BETWEEN_SECTIONS).max(0.0)
        };
        let all = &self.menu.sections;
        let at = |half: usize| high(&all[..half]).max(high(&all[half..]));
        (0..=all.len())
            .map(|half| (half, at(half)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or_default()
    }

    /// As big as everything in it. The screen may have less room, and then it
    /// scrolls.
    pub fn size(&self) -> Size {
        let lines = self.menu.computer.len().div_ceil(2);
        #[allow(clippy::cast_precision_loss)]
        let computer = 32.0 + lines as f32 * (ROW + BETWEEN_ROWS) - BETWEEN_ROWS;
        Size::new(WIDE, AROUND + computer + self.halves().1)
    }

    pub fn view<'a>(&'a self, private: bool, date: String) -> Element<'a, Message> {
        iced::widget::responsive(move |room| self.card(private, date.clone(), room.width)).into()
    }

    fn card<'a>(&'a self, private: bool, date: String, width: f32) -> Element<'a, Message> {
        let chip = |label: &str, say: &'a str| {
            button(text(look::word(label)).size(14))
                .padding(Padding::from([6, 14]))
                .on_press(Message::FromMenu(say.to_string()))
                .style(|_, status| super::choice_style(false, status))
        };
        let private = match private {
            true => chip(t!("window_menu.end_private_chat"), "end the private chat"),
            false => chip(t!("window_menu.private_chat"), "private chat"),
        };
        let top = row![
            chip(t!("window_menu.chats"), "show my chats"),
            chip(t!("window_menu.new_chat"), "new chat"),
            private,
            space().width(Fill),
            chip(t!("window_menu.os_settings"), "open settings"),
        ]
        .spacing(10)
        .align_y(iced::Center);
        // Right under the time, whatever stands on both sides of it.
        let date = (width >= TWO_HALVES).then(|| {
            container(text(date).size(12).color(look::faint()))
                .center_x(Fill)
                .center_y(Fill)
        });
        let top = stack![top].push(date);
        // The numbers of the rows go on from section to section.
        let mut number = self.menu.computer.len();
        let mut sections: Vec<Element<'a, Message>> = Vec::new();
        for section in &self.menu.sections {
            sections.push(self.section(section, number));
            number += section.rows.len();
        }
        let second = sections.split_off(self.halves().0);
        let halves =
            [sections, second].map(|half| Column::with_children(half).spacing(BETWEEN_SECTIONS));
        let [first, second] = halves;
        let rows: Element<'a, Message> = if width >= TWO_HALVES {
            row![first.width(Fill), second.width(Fill)]
                .spacing(48)
                .into()
        } else {
            column![first, second].spacing(BETWEEN_SECTIONS).into()
        };
        let computer = self.computer(width);
        let hint = self
            .says
            .as_deref()
            .unwrap_or(t!("window_menu.you_can_also_just_say_it"));
        let bottom = row![
            text(hint)
                .size(12)
                .color(match self.says {
                    Some(_) => look::ink(),
                    None => look::faint(),
                })
                .width(Fill),
            text(t!("window_menu.how_the_keys_work"))
                .size(12)
                .color(look::faint()),
        ]
        .spacing(16);
        let inside = column![
            container(top).padding(Padding::from([14, 24])),
            line(),
            container(computer).padding(Padding::from([16, 24])),
            line(),
            scrollable(container(rows).padding(Padding::from([16, 24]))).height(Fill),
            line(),
            container(bottom).padding(Padding::from([10, 24])),
        ];
        container(inside)
            .width(Fill)
            .height(Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(look::inset())),
                border: border::width(1).color(look::line()),
                ..container::Style::default()
            })
            .into()
    }

    /// The computer itself, always in sight, in the same two halves.
    fn computer(&self, width: f32) -> Element<'_, Message> {
        let rows = self.menu.computer.iter().enumerate();
        let mut rows: Vec<Element<'_, Message>> = rows
            .map(|(number, setting)| {
                let at = self.at.filter(|(row, _)| *row == number).map(|(_, c)| c);
                self.setting(setting, number, at)
            })
            .collect();
        let second = rows.split_off(rows.len().div_ceil(2));
        let halves = [rows, second].map(|half| Column::with_children(half).spacing(BETWEEN_ROWS));
        let [first, second] = halves;
        if width >= TWO_HALVES {
            row![first.width(Fill), second.width(Fill)]
                .spacing(48)
                .into()
        } else {
            column![first, second].spacing(BETWEEN_ROWS).into()
        }
    }

    fn section<'a>(&'a self, section: &'a Section, first: usize) -> Element<'a, Message> {
        let title = text(look::word(&section.title))
            .size(12)
            .color(look::accent());
        let mut all = column![title].spacing(BETWEEN_ROWS);
        for (i, setting) in section.rows.iter().enumerate() {
            let number = first + i;
            let at = self.at.filter(|(row, _)| *row == number).map(|(_, c)| c);
            all = all.push(self.setting(setting, number, at));
        }
        all.into()
    }

    fn setting<'a>(
        &'a self,
        setting: &'a Setting,
        number: usize,
        at: Option<usize>,
    ) -> Element<'a, Message> {
        let label = text(look::word(&setting.label)).size(14).width(Fill);
        let control: Element<'a, Message> = match setting.kind {
            Kind::Switch => switch(setting, at.is_some()),
            Kind::Pick => pick(setting, at),
            Kind::Slide => self.slide(setting, number, at),
            Kind::Link => link(setting, at.is_some()),
        };
        let beside = setting.beside.as_ref().map(|choice| {
            button(text(&choice.label).size(12))
                .padding(Padding::from([4, 9]))
                .on_press(Message::Pick(choice.say.clone()))
                .style(|_, status| super::choice_style(false, status))
        });
        row![label]
            .push(beside)
            .push(control)
            .spacing(16)
            .height(ROW)
            .align_y(iced::Center)
            .into()
    }

    fn slide<'a>(
        &self,
        setting: &'a Setting,
        number: usize,
        at: Option<usize>,
    ) -> Element<'a, Message> {
        let last = u32::try_from(setting.choices.len() - 1).unwrap_or(0);
        let held = self.held.filter(|(row, _)| *row == number);
        let shown = held.map(|(_, to)| to).or(at).or(setting.now).unwrap_or(0);
        let value = u32::try_from(shown).unwrap_or(0);
        let label = setting.choices.get(shown).map_or("", |c| &c.label);
        let lit = at.is_some();
        row![
            slider(0..=last, value, move |to| Message::Slide(
                number,
                to as usize
            ))
            .on_release(Message::SlideDone)
            .width(150)
            .style(|_, _| slider::Style {
                rail: slider::Rail {
                    backgrounds: (
                        Background::Color(look::accent()),
                        Background::Color(look::line())
                    ),
                    width: 4.0,
                    border: border::rounded(2),
                },
                handle: slider::Handle {
                    shape: slider::HandleShape::Circle { radius: 7.0 },
                    background: Background::Color(look::ink()),
                    border_width: 0.0,
                    border_color: look::line(),
                },
            }),
            container(text(label).size(13))
                .width(72)
                .padding(Padding::from([4, 0]))
                .center_x(72)
                .style(move |_| container::Style {
                    background: Some(Background::Color(look::paper())),
                    border: border::rounded(8).width(1).color(if lit {
                        look::accent()
                    } else {
                        look::line()
                    }),
                    ..container::Style::default()
                }),
        ]
        .spacing(14)
        .align_y(iced::Center)
        .into()
    }
}

fn line() -> Element<'static, Message> {
    container(space())
        .width(Fill)
        .height(1)
        .style(|_| container::Style {
            background: Some(Background::Color(look::line())),
            ..container::Style::default()
        })
        .into()
}

/// A round knob that is left when off and right when on.
fn switch(setting: &Setting, lit: bool) -> Element<'_, Message> {
    let on = setting.now == Some(1);
    let knob = container(space())
        .width(14)
        .height(14)
        .style(move |_| container::Style {
            background: Some(Background::Color(if on {
                look::inset()
            } else {
                look::ink()
            })),
            border: border::rounded(7),
            ..container::Style::default()
        });
    let knob = match on {
        true => container(knob).align_right(Fill),
        false => container(knob).align_left(Fill),
    };
    button(knob.center_y(Fill))
        .width(34)
        .height(18)
        .padding(Padding::from([0, 2]))
        .on_press(Message::Pick(setting.choices[usize::from(!on)].say.clone()))
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if on {
                    look::accent()
                } else {
                    look::line()
                })),
                border: border::rounded(9)
                    .width(if lit || hovered { 1 } else { 0 })
                    .color(if on { look::ink() } else { look::accent() }),
                ..button::Style::default()
            }
        })
        .into()
}

fn pick(setting: &Setting, at: Option<usize>) -> Element<'_, Message> {
    let choices = setting.choices.iter().enumerate().map(|(i, choice)| {
        let now = setting.now == Some(i);
        let here = at == Some(i);
        button(text(&choice.label).size(12))
            .padding(Padding::from([4, 9]))
            .on_press(Message::Pick(choice.say.clone()))
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: now.then_some(Background::Color(look::line())),
                    text_color: if now || hovered || here {
                        look::ink()
                    } else {
                        look::faint()
                    },
                    border: border::rounded(7).width(1).color(if here {
                        look::accent()
                    } else {
                        Color::TRANSPARENT
                    }),
                    ..button::Style::default()
                }
            })
            .into()
    });
    container(Row::with_children(choices))
        .style(|_| container::Style {
            background: Some(Background::Color(look::paper())),
            border: border::rounded(8).width(1).color(look::line()),
            ..container::Style::default()
        })
        .into()
}

fn link(setting: &Setting, lit: bool) -> Element<'_, Message> {
    let Some(choice) = setting.choices.first() else {
        return space().into();
    };
    button(text(&choice.label).size(13))
        .padding(0)
        .on_press(Message::FromMenu(choice.say.clone()))
        .style(move |_, status| button::Style {
            background: None,
            text_color: match status {
                button::Status::Hovered | button::Status::Pressed => look::ink(),
                _ if lit => look::ink(),
                _ => look::accent(),
            },
            ..button::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use talkos_core::core::assistant::menu::Choice;

    fn setting(kind: Kind, count: usize, now: Option<usize>) -> Setting {
        Setting {
            label: "One".into(),
            kind,
            choices: (0..count)
                .map(|i| Choice {
                    label: i.to_string(),
                    say: format!("say {i}"),
                })
                .collect(),
            now,
            beside: None,
        }
    }

    #[test]
    fn works_with_the_keys_alone() {
        let rows = vec![
            setting(Kind::Pick, 3, Some(1)),
            setting(Kind::Switch, 2, Some(1)),
        ];
        let mut open = Open::new(Menu {
            sections: vec![Section {
                title: "All".into(),
                rows,
            }],
            ..Menu::default()
        });
        assert_eq!(open.taken(), None);
        open.step(true);
        // Starts at how it is, and stops at the ends.
        assert_eq!(open.taken().as_deref(), Some("say 1"));
        open.along(true);
        open.along(true);
        assert_eq!(open.taken().as_deref(), Some("say 2"));
        open.step(true);
        open.step(true);
        // On, so Enter switches it off.
        assert_eq!(open.taken().as_deref(), Some("say 0"));
        open.step(false);
        assert_eq!(open.at, Some((0, 1)));
    }
}
