//! The small pictures in the corner of the menu, drawn here so that they need no
//! font and stay sharp at every size.

use std::f32::consts::PI;

use iced::widget::canvas::{self, path, Canvas, Frame, LineCap, LineJoin, Path, Stroke};
use iced::{mouse, Color, Element, Point, Radians, Rectangle, Renderer, Size, Theme};
use talkos_core::core::assistant::menu::Picture;

pub const SIZE: f32 = 18.0;

/// What the window itself draws beside those of the menu.
#[derive(Debug, Clone, Copy)]
pub enum Which {
    Menu(Picture),
    /// A sheet with a corner folded over.
    Paper,
    Folder,
    /// The signs that every player has.
    Play,
    Pause,
    Next,
    /// Out of the way, and it goes on.
    Dash,
    Cross,
    /// To see what he read for an answer.
    Eye,
}

struct Drawn(Which, Color);

pub fn draw<'a, Message: 'a>(picture: Picture, color: Color) -> Element<'a, Message> {
    draw_at(SIZE, Which::Menu(picture), color)
}

pub fn draw_at<'a, Message: 'a>(size: f32, picture: Which, color: Color) -> Element<'a, Message> {
    Canvas::new(Drawn(picture, color))
        .width(size)
        .height(size)
        .into()
}

/// Everything below is on a sheet of 24 by 24.
struct Sheet {
    frame: Frame,
    one: f32,
    color: Color,
    bold: bool,
}

impl Sheet {
    fn at(&self, x: f32, y: f32) -> Point {
        Point::new(x * self.one, y * self.one)
    }

    fn stroke(&mut self, path: &Path) {
        let line = Stroke::default()
            .with_color(self.color)
            .with_width(if self.bold { 4.2 } else { 1.9 } * self.one)
            .with_line_cap(LineCap::Round)
            .with_line_join(LineJoin::Round);
        self.frame.stroke(path, line);
    }

    fn lines(&mut self, points: &[(f32, f32)]) {
        let path = Path::new(|path| {
            for (i, (x, y)) in points.iter().enumerate() {
                match i {
                    0 => path.move_to(self.at(*x, *y)),
                    _ => path.line_to(self.at(*x, *y)),
                }
            }
        });
        self.stroke(&path);
    }

    /// A piece of a circle, in degrees with 0 at the right and going down.
    fn arc(&mut self, center: (f32, f32), radius: f32, from: f32, to: f32) {
        let arc = path::Arc {
            center: self.at(center.0, center.1),
            radius: radius * self.one,
            start_angle: Radians(from * PI / 180.0),
            end_angle: Radians(to * PI / 180.0),
        };
        self.stroke(&Path::new(|path| path.arc(arc)));
    }

    fn filled(&mut self, path: &Path) {
        self.frame.fill(path, self.color);
    }

    fn block(&mut self, x: f32, y: f32, wide: f32, high: f32) {
        let size = Size::new(wide * self.one, high * self.one);
        let block = Path::rounded_rectangle(self.at(x, y), size, self.one.into());
        self.filled(&block);
    }

    /// One that points to the right, from here on.
    fn triangle(&mut self, x: f32) {
        let triangle = Path::new(|path| {
            path.move_to(self.at(x, 5.0));
            path.line_to(self.at(x + 12.0, 12.0));
            path.line_to(self.at(x, 19.0));
            path.close();
        });
        self.filled(&triangle);
        self.stroke(&triangle);
    }

    fn cable(&mut self) {
        self.block(8.5, 2.5, 7.0, 6.0);
        self.block(1.5, 15.5, 7.0, 6.0);
        self.block(15.5, 15.5, 7.0, 6.0);
        self.lines(&[(12.0, 8.0), (12.0, 12.0)]);
        self.lines(&[(5.0, 16.0), (5.0, 12.0), (19.0, 12.0), (19.0, 16.0)]);
    }

    fn wireless(&mut self) {
        for radius in [5.5, 10.0, 14.5] {
            self.arc((12.0, 19.5), radius, -135.0, -45.0);
        }
        let dot = Path::circle(self.at(12.0, 19.0), 1.8 * self.one);
        self.filled(&dot);
    }

    fn bell(&mut self) {
        let bell = Path::new(|path| {
            path.move_to(self.at(4.5, 17.5));
            path.bezier_curve_to(self.at(7.0, 15.0), self.at(6.5, 12.5), self.at(6.5, 10.0));
            path.bezier_curve_to(self.at(6.5, 2.0), self.at(17.5, 2.0), self.at(17.5, 10.0));
            path.bezier_curve_to(
                self.at(17.5, 12.5),
                self.at(17.0, 15.0),
                self.at(19.5, 17.5),
            );
            path.close();
        });
        self.filled(&bell);
        self.stroke(&bell);
        self.arc((12.0, 19.0), 2.4, 20.0, 160.0);
    }

    /// Two lids that meet at both ends, and the pupil between them.
    fn eye(&mut self) {
        let lids = Path::new(|path| {
            path.move_to(self.at(1.8, 12.0));
            path.bezier_curve_to(self.at(6.5, 3.6), self.at(17.5, 3.6), self.at(22.2, 12.0));
            path.bezier_curve_to(self.at(17.5, 20.4), self.at(6.5, 20.4), self.at(1.8, 12.0));
            path.close();
        });
        self.stroke(&lids);
        let pupil = Path::circle(self.at(12.0, 12.0), 3.5 * self.one);
        self.filled(&pupil);
    }

    fn speaker(&mut self) {
        let speaker = Path::new(|path| {
            path.move_to(self.at(2.5, 9.5));
            for (x, y) in [
                (6.0, 9.5),
                (11.0, 5.0),
                (11.0, 19.0),
                (6.0, 14.5),
                (2.5, 14.5),
            ] {
                path.line_to(self.at(x, y));
            }
            path.close();
        });
        self.filled(&speaker);
        self.stroke(&speaker);
    }

    /// A line through it, with a gap beside it so that both can be seen.
    fn crossed_out(&mut self, behind: Color) {
        let ink = std::mem::replace(&mut self.color, behind);
        self.lines(&[(5.3, 2.0), (22.0, 18.7)]);
        self.color = ink;
        self.lines(&[(3.5, 3.5), (20.5, 20.5)]);
    }
}

impl<Message> canvas::Program<Message> for Drawn {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut sheet = Sheet {
            frame: Frame::new(renderer, bounds.size()),
            one: bounds.width / 24.0,
            color: self.1,
            bold: false,
        };
        // What is drawn again is found by the shapes, and a straight line is
        // none. This one covers all of it.
        let all = Path::rectangle(Point::ORIGIN, bounds.size());
        sheet.frame.fill(&all, Color::TRANSPARENT);
        let behind = crate::look::inset();
        match self.0 {
            Which::Paper => {
                sheet.lines(&[
                    (14.0, 2.5),
                    (5.0, 2.5),
                    (5.0, 21.5),
                    (19.0, 21.5),
                    (19.0, 7.5),
                    (14.0, 2.5),
                    (14.0, 7.5),
                    (19.0, 7.5),
                ]);
            }
            Which::Folder => {
                sheet.lines(&[
                    (2.5, 19.5),
                    (2.5, 4.5),
                    (9.0, 4.5),
                    (11.5, 7.5),
                    (21.5, 7.5),
                    (21.5, 19.5),
                    (2.5, 19.5),
                ]);
            }
            Which::Play => sheet.triangle(6.5),
            Which::Pause => {
                sheet.block(5.5, 4.0, 4.5, 16.0);
                sheet.block(14.0, 4.0, 4.5, 16.0);
            }
            Which::Next => {
                sheet.triangle(3.5);
                sheet.block(17.5, 4.5, 3.5, 15.0);
            }
            Which::Dash => sheet.block(4.0, 14.5, 16.0, 3.2),
            Which::Cross => {
                sheet.bold = true;
                sheet.lines(&[(5.0, 5.0), (19.0, 19.0)]);
                sheet.lines(&[(19.0, 5.0), (5.0, 19.0)]);
            }
            Which::Eye => sheet.eye(),
            Which::Menu(Picture::Cable) => sheet.cable(),
            Which::Menu(Picture::Wireless) => sheet.wireless(),
            Which::Menu(Picture::Mobile) => {
                for (i, high) in [5.0, 9.5, 14.0, 18.5].into_iter().enumerate() {
                    #[allow(clippy::cast_precision_loss)]
                    let x = 2.5 + 5.0 * i as f32;
                    sheet.block(x, 21.0 - high, 3.5, high);
                }
            }
            Which::Menu(Picture::Offline) => {
                sheet.cable();
                sheet.crossed_out(behind);
            }
            Which::Menu(Picture::Bell) => sheet.bell(),
            Which::Menu(Picture::BellOff) => {
                sheet.bell();
                sheet.crossed_out(behind);
            }
            Which::Menu(Picture::Sound(percent)) => {
                sheet.speaker();
                let louder = [(4.0, 0), (7.3, 33), (10.6, 66)];
                for (radius, from) in louder {
                    if percent > from {
                        sheet.arc((11.5, 12.0), radius, -45.0, 45.0);
                    }
                }
            }
            Which::Menu(Picture::SoundOff) => {
                sheet.speaker();
                sheet.lines(&[(15.5, 9.0), (21.5, 15.0)]);
                sheet.lines(&[(21.5, 9.0), (15.5, 15.0)]);
            }
            Which::Menu(Picture::Power) => {
                sheet.arc((12.0, 13.0), 8.3, -55.0, 235.0);
                sheet.lines(&[(12.0, 2.5), (12.0, 11.5)]);
            }
        }
        vec![sheet.frame.into_geometry()]
    }
}
