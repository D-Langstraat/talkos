//! For how long one click is enough, after a password was typed. It stays in
//! sight for as long as it's so, with the way to end it right beside it.

use iced::widget::button::{self};
use iced::widget::{container, row, space};
use iced::{border, Background, Element, Fill, Padding};
use talkos_core::core::assistant::one_password::left;
use talkos_core::t;

use crate::aloud::button;
use crate::look::{self, text};
use crate::Message;

pub fn line(seconds: Option<u64>) -> Option<Element<'static, Message>> {
    let left = left(seconds?);
    let locks = button(text(t!("one_password.lock_now")).size(13))
        .padding(Padding::from([4, 12]))
        .on_press(Message::LockNow)
        .style(|_, status| crate::choice_style(false, status));
    let all = row![
        text(t!("one_password.unlocked"))
            .size(15)
            .color(look::ink()),
        text(left).size(13).color(look::faint()),
        space().width(Fill),
        locks
    ]
    .spacing(12)
    .align_y(iced::Center);
    let line = container(all)
        .padding(Padding::from([6, 14]))
        .width(Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(look::inset())),
            border: border::rounded(12).width(1).color(look::accent()),
            ..container::Style::default()
        });
    Some(container(line).padding(Padding::ZERO.bottom(6)).into())
}

/// For a slim window: a press on it is the end of it.
pub fn short(seconds: Option<u64>) -> Option<Element<'static, Message>> {
    seconds?;
    let shown = text(t!("one_password.lock_now"))
        .size(13)
        .color(look::accent());
    Some(
        button(shown)
            .padding(Padding::from([2, 6]))
            .on_press(Message::LockNow)
            .style(|_, status| button::Style {
                text_color: look::ink(),
                background: matches!(status, button::Status::Hovered)
                    .then_some(Background::Color(look::line())),
                border: border::rounded(8),
                ..button::Style::default()
            })
            .into(),
    )
}
