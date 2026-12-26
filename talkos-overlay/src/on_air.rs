//! A line for what plays while its own window is out of sight, so nobody has
//! to wonder where the music comes from.

use iced::widget::button::{self};
use iced::widget::{container, row, space};
use iced::{border, Background, Element, Fill, Padding};
use talkos_core::core::desktop::players::OnAir;
use talkos_core::core::text::shorten;
use talkos_core::t;
use talkos_service::protocol::OnPlayer;

use crate::aloud::button;
use crate::look::{self, text};
use crate::Message;

fn press<'a>(label: &'a str, what: OnPlayer) -> Element<'a, Message> {
    button(text(label).size(13))
        .padding(Padding::from([4, 12]))
        .on_press(Message::OnPlayer(what))
        .style(|_, status| crate::choice_style(false, status))
        .into()
}

pub fn line(on: Option<&OnAir>) -> Option<Element<'_, Message>> {
    let on = on?;
    let where_from = match on.text.is_empty() {
        true => t!("window.plays_in", name = on.name),
        false => on.name.clone(),
    };
    let mut all = row![].spacing(12).align_y(iced::Center);
    if !on.text.is_empty() {
        all = all.push(text(shorten(&on.text, 60)).size(15).color(match on.plays {
            true => look::ink(),
            false => look::faint(),
        }));
    }
    all = all
        .push(text(where_from).size(13).color(look::faint()))
        .push(space().width(Fill));
    all = match on.plays {
        true => all
            .push(press(t!("window.pause"), OnPlayer::Pause))
            .push(press(t!("window.next_song"), OnPlayer::Next)),
        false => all.push(press(t!("window.go_on"), OnPlayer::GoOn)),
    };
    if on.can_quit {
        all = all.push(press(t!("window.close_it"), OnPlayer::Quit));
    }
    let line = container(all)
        .padding(Padding::from([6, 14]))
        .width(Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(look::inset())),
            border: border::rounded(12).width(1).color(look::line()),
            ..container::Style::default()
        });
    Some(container(line).padding(Padding::ZERO.bottom(6)).into())
}

/// For a slim window, where there is no room for buttons.
pub fn short(on: Option<&OnAir>) -> Option<Element<'_, Message>> {
    let on = on.filter(|on| on.plays)?;
    let said = match on.text.is_empty() {
        true => &on.name,
        false => &on.text,
    };
    let shown = text(shorten(said, 28)).size(13).color(look::faint());
    let more = t!("window.what_plays");
    Some(
        button(shown)
            .padding(Padding::from([2, 6]))
            .on_press(Message::Say(more.to_string()))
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
