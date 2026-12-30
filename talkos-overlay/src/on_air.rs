//! A line for what plays while its own window is out of sight, so nobody has
//! to wonder where the music comes from.

use iced::widget::button::{self};
use iced::widget::{container, row, space, tooltip};
use iced::{border, Background, Color, Element, Fill, Padding};
use talkos_core::core::assistant::menu::Picture;
use talkos_core::core::assistant::players::HIDE_IT;
use talkos_core::core::desktop::players::OnAir;
use talkos_core::core::text::shorten;
use talkos_core::t;
use talkos_service::protocol::OnPlayer;

use crate::aloud::button;
use crate::look::{self, text};
use crate::pictures::{draw_at, Which};
use crate::Message;

/// So big are the signs on the buttons.
const SIGN: f32 = 15.0;
const AROUND: [f32; 2] = [5.0, 9.0];

/// A sign that every player has, and its name for whoever holds the mouse
/// over it or has the window read out.
fn press<'a>(sign: Which, color: Color, name: &'a str, does: Message) -> Element<'a, Message> {
    let button = button(draw_at(SIGN, sign, color))
        .named(name)
        .padding(Padding::from(AROUND))
        .on_press(does)
        .style(|_, status| crate::choice_style(false, status));
    let name = container(text(name).size(12))
        .padding([4, 8])
        .style(crate::inset);
    tooltip(button, name, tooltip::Position::Top).into()
}

/// Play or pause, next, mute, hide, close: always in this order and always in
/// the same place, whatever plays.
pub fn line<'a>(on: Option<&'a OnAir>, hidden: bool) -> Option<Element<'a, Message>> {
    let on = on.filter(|_| !hidden)?;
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
    let player = |sign, name, what| press(sign, look::ink(), name, Message::OnPlayer(what));
    let play = match on.plays {
        true => player(Which::Pause, t!("window.pause"), OnPlayer::Pause),
        false => player(Which::Play, t!("window.play"), OnPlayer::GoOn),
    };
    let mute = match on.muted {
        true => player(
            Which::Menu(Picture::SoundOff),
            t!("window.unmute"),
            OnPlayer::Unmute,
        ),
        false => player(
            Which::Menu(Picture::Sound(100)),
            t!("window.mute"),
            OnPlayer::Mute,
        ),
    };
    let hide = Message::Say(HIDE_IT.to_string());
    let close: Element<'_, Message> = match on.can_quit {
        true => press(
            Which::Cross,
            look::danger(),
            t!("window.close_it"),
            Message::OnPlayer(OnPlayer::Quit),
        ),
        // A page in a browser has nothing to close. The others stay put.
        false => space().width(SIGN + 2.0 * AROUND[1]).into(),
    };
    let buttons = row![
        play,
        player(Which::Next, t!("window.next_song"), OnPlayer::Next),
        mute,
        press(Which::Dash, look::ink(), t!("window.hide_it"), hide),
        close,
    ];
    all = all
        .push(text(where_from).size(13).color(look::faint()))
        .push(space().width(Fill))
        .push(buttons.spacing(6));
    let line = container(all)
        .padding(Padding::from([5, 14]))
        .width(Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(look::inset())),
            border: border::rounded(12).width(1).color(look::line()),
            ..container::Style::default()
        });
    Some(container(line).padding(Padding::ZERO.bottom(6)).into())
}

/// For a slim window, where there is no room for buttons.
pub fn short(on: Option<&OnAir>, hidden: bool) -> Option<Element<'_, Message>> {
    let on = on.filter(|on| on.plays && !hidden)?;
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
