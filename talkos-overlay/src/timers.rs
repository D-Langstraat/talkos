// ============================================================================
// File: talkos-overlay/src/timers.rs
// Module: Timers (in the window)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Shows what counts down, in sight as long as it runs: a line of its own with
// buttons, and beside the time when there is only room for that.
//
//   - Only the picture is made here. The timers are kept by the service, and a
//     press sends it a message.
// ============================================================================

use chrono::{DateTime, Local};
use iced::widget::button::{self};
use iced::widget::{container, row, space, Column};
use iced::{border, Background, Color, Element, Fill, Padding};
use talkos_core::core::assistant::Choice;
use talkos_core::core::timers::{Kind, State, Timer};
use talkos_core::t;
use talkos_service::protocol::OnTimer;

use crate::aloud::button;
use crate::look::{self, text};
use crate::Message;

/// Returns what a timer shows at this moment, like "4:32" or "1:05:09".
fn face(timer: &Timer, now: DateTime<Local>) -> String {
    let ms = timer.shows(now).num_milliseconds();
    // A timer shows its whole length first, and nothing only when it is over.
    let all = match timer.kind {
        Kind::Stopwatch => ms / 1000,
        _ => (ms + 999) / 1000,
    };
    match all / 3600 {
        0 => format!("{}:{:02}", all / 60, all % 60),
        hours => format!("{hours}:{:02}:{:02}", all / 60 % 60, all % 60),
    }
}

/// The color of the numbers: one that rings stands out, and one that waits is
/// faint.
fn color(timer: &Timer) -> Color {
    match timer.state {
        State::Rings => look::cloud(),
        State::Paused => look::faint(),
        _ => look::ink(),
    }
}

/// A button with this text for the timer with the number `id`.
fn press<'a>(label: &'a str, id: i64, what: OnTimer) -> Element<'a, Message> {
    button(text(label).size(13))
        .padding(Padding::from([4, 12]))
        .on_press(Message::OnTimer(id, what))
        .style(|_, status| crate::choice_style(false, status))
        .into()
}

/// The line for one timer: its name or what it is, the time, and the buttons
/// that make sense right now.
fn line(timer: &Timer, now: DateTime<Local>) -> Element<'_, Message> {
    let named = match (timer.kind, timer.name.is_empty()) {
        (_, false) => timer.name.as_str(),
        (Kind::Timer, true) => t!("window.timer"),
        (Kind::Alarm, true) => t!("window.alarm"),
        (Kind::Stopwatch, true) => t!("window.stopwatch"),
    };
    let mut all = row![
        text(named).size(14).color(look::faint()),
        text(face(timer, now)).size(24).color(color(timer)),
        space().width(Fill),
    ]
    .spacing(12)
    .align_y(iced::Center);
    match timer.state {
        State::Runs => all = all.push(press(t!("window.pause"), timer.id, OnTimer::Pause)),
        State::Paused => all = all.push(press(t!("window.go_on"), timer.id, OnTimer::GoOn)),
        _ => {}
    }
    if timer.kind == Kind::Timer {
        all = all.push(press(t!("window.one_more_minute"), timer.id, OnTimer::More));
    }
    all = all.push(press(t!("window.stop_it"), timer.id, OnTimer::Stop));
    let rings = timer.state == State::Rings;
    container(all)
        .padding(Padding::from([6, 14]))
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(look::inset())),
            border: border::rounded(12).width(1).color(match rings {
                true => look::cloud(),
                false => look::line(),
            }),
            ..container::Style::default()
        })
        .into()
}

/// More than these don't get a line each.
const MOST: usize = 4;

/// Whether these buttons are on the line of one timer already, like "pause
/// timer 3". Buttons that ask which timer stay.
pub fn has_these_buttons(timers: &[Timer], choices: &[Choice]) -> bool {
    let of = |choice: &Choice| -> Option<i64> {
        let (_, id) = choice.say.rsplit_once(" timer ")?;
        id.parse().ok()
    };
    let Some(id) = choices.first().and_then(of) else {
        return false;
    };
    choices.iter().all(|choice| of(choice) == Some(id))
        && timers.iter().take(MOST).any(|timer| timer.id == id)
}

/// Returns a line for each, in the order they came in, or None if there are no
/// timers.
pub fn lines(timers: &[Timer]) -> Option<Element<'_, Message>> {
    let now = Local::now();
    let all = timers.iter().take(MOST).map(|timer| line(timer, now));
    (!timers.is_empty()).then(|| {
        container(Column::with_children(all).spacing(6))
            .padding(Padding::ZERO.bottom(6))
            .into()
    })
}

/// Returns the first of them, for a slim window, or None if there is none. A
/// press on it asks for all of them, and one that rings has a button to stop.
pub fn first(timers: &[Timer]) -> Option<Element<'_, Message>> {
    let timer = timers.first()?;
    let shown = text(face(timer, Local::now())).size(14).color(color(timer));
    if timer.state == State::Rings {
        let stop = press(t!("window.stop_it"), timer.id, OnTimer::Stop);
        return Some(row![shown, stop].spacing(8).align_y(iced::Center).into());
    }
    let more = t!("window.how_much_is_left");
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    /// A timer begins with its full time and ends at zero, and a stopwatch
    /// counts only seconds that are over.
    #[test]
    fn a_timer_starts_with_its_whole_length() {
        let timer = Timer::new(Kind::Timer, "", Duration::minutes(5));
        let now = Local::now();
        assert_eq!(face(&timer, now), "5:00");
        assert_eq!(face(&timer, now + Duration::milliseconds(1500)), "4:59");
        assert_eq!(face(&timer, now + Duration::minutes(6)), "0:00");
        let long = Timer::new(Kind::Timer, "", Duration::seconds(3909));
        let now = Local::now();
        assert_eq!(face(&long, now), "1:05:09");
        let watch = Timer::new(Kind::Stopwatch, "", Duration::zero());
        assert_eq!(face(&watch, now + Duration::milliseconds(61_900)), "1:01");
    }
    /// Buttons that all belong to one timer in sight are there already. Those
    /// that ask which one, or do something else, are not.
    #[test]
    fn the_buttons_of_a_timer_are_there_once() {
        let mut timer = Timer::new(Kind::Timer, "", Duration::minutes(5));
        timer.id = 3;
        let all = [timer];
        let buttons = |says: &[&str]| -> Vec<Choice> {
            says.iter().map(|says| Choice::new("x", *says)).collect()
        };
        let set = ["pause timer 3", "add 1 minute to timer 3", "stop timer 3"];
        assert!(has_these_buttons(&all, &buttons(&set)));
        assert!(!has_these_buttons(&[], &buttons(&set)));
        // "Which one?" needs its answers.
        let which = ["pause timer 3", "pause timer 4"];
        assert!(!has_these_buttons(&all, &buttons(&which)));
        assert!(!has_these_buttons(&all, &buttons(&["undo that"])));
        assert!(!has_these_buttons(&all, &[]));
    }
}

// END OF FILE
