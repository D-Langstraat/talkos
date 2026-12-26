//! The mic at the end of the line to type in, drawn here so that it needs no
//! font and stays sharp at every size.

use iced::widget::button::{self as pressed};
use iced::widget::canvas::{self, Canvas, LineCap, Path, Stroke};
use iced::widget::tooltip;
use iced::{border, mouse, Background, Color, Element, Point, Rectangle, Renderer, Size, Theme};
use talkos_core::t;

use crate::{aloud, look, Message};

const SIZE: f32 = 22.0;

struct Mic(Color);

impl<Message> canvas::Program<Message> for Mic {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        // So that all of it is drawn again when it changes.
        let all = Path::rectangle(Point::ORIGIN, bounds.size());
        frame.fill(&all, Color::TRANSPARENT);
        let one = bounds.width / 24.0;
        let at = |x: f32, y: f32| Point::new(x * one, y * one);
        let line = Stroke::default()
            .with_color(self.0)
            .with_width(1.7 * one)
            .with_line_cap(LineCap::Round);
        let head = Path::rounded_rectangle(
            at(8.5, 2.5),
            Size::new(7.0 * one, 12.0 * one),
            (3.5 * one).into(),
        );
        let holder = Path::new(|path| {
            path.move_to(at(5.0, 11.0));
            path.bezier_curve_to(at(5.0, 20.3), at(19.0, 20.3), at(19.0, 11.0));
            path.move_to(at(12.0, 18.0));
            path.line_to(at(12.0, 21.5));
        });
        frame.stroke(&head, line);
        frame.stroke(&holder, line);
        vec![frame.into_geometry()]
    }
}

/// In its place while the line takes a password or a key.
struct Lock(Color);

impl<Message> canvas::Program<Message> for Lock {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        // So that all of it is drawn again when it changes.
        let all = Path::rectangle(Point::ORIGIN, bounds.size());
        frame.fill(&all, Color::TRANSPARENT);
        let one = bounds.width / 24.0;
        let at = |x: f32, y: f32| Point::new(x * one, y * one);
        let body = Path::rounded_rectangle(
            at(4.5, 10.5),
            Size::new(15.0 * one, 11.0 * one),
            (2.0 * one).into(),
        );
        let bow = Path::new(|path| {
            path.move_to(at(7.5, 10.5));
            path.line_to(at(7.5, 7.5));
            path.bezier_curve_to(at(7.5, 1.5), at(16.5, 1.5), at(16.5, 7.5));
            path.line_to(at(16.5, 10.5));
        });
        frame.fill(&body, self.0);
        let line = Stroke::default().with_color(self.0).with_width(2.0 * one);
        frame.stroke(&bow, line);
        vec![frame.into_geometry()]
    }
}

pub fn lock<'a, Message: 'a>() -> Element<'a, Message> {
    let lock = Canvas::new(Lock(look::cloud())).width(SIZE).height(SIZE);
    iced::widget::container(lock).padding(6).into()
}

pub fn button<'a>(message: Message) -> Element<'a, Message> {
    let mic = Canvas::new(Mic(look::faint())).width(SIZE).height(SIZE);
    let press = aloud::button(mic)
        .named(t!("window.mic"))
        .padding(6)
        .on_press(message)
        .style(|_, status| pressed::Style {
            background: matches!(status, pressed::Status::Hovered | pressed::Status::Pressed)
                .then(|| Background::Color(look::line())),
            border: border::rounded(17),
            ..pressed::Style::default()
        });
    let about = iced::widget::container(look::text(t!("window.mic")).size(12).color(look::ink()))
        .padding([4, 10])
        .style(|_| iced::widget::container::Style {
            background: Some(Background::Color(look::inset())),
            border: border::rounded(8).width(1).color(look::line()),
            ..Default::default()
        });
    tooltip(press, about, tooltip::Position::Left).into()
}
