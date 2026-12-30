// ============================================================================
// File: talkos-overlay/src/in_sight.rs
// Module: In Sight (pictures in an answer)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Shows a picture in an answer, small. A press opens it.
//
//   - The pictures are read from the disk by `small`, in the background. Until
//     then an empty place of about the same size stands there.
//   - The small one is kept in memory and not the whole picture, so many of
//     them fit.
//   - The same pictures stand above the typing line before they are sent, and
//     beside the words of the person afterwards.
// ============================================================================

use std::collections::HashMap;
use std::path::Path;

use iced::widget::image::Handle;
use iced::widget::{column, container, image, row, space, stack, text};
use iced::{border, ContentFit, Element, Length, Padding};
use image_files::{DynamicImage, ImageDecoder, ImageReader, Limits};
use talkos_core::core::assistant::InSight;
use talkos_core::t;

use iced::widget::button::{Status, Style};

use crate::aloud::button;
use crate::{look, Message};

/// As high as it gets in the window.
const HIGH: f32 = 220.0;
/// Twice that, for a screen with small dots.
const DOTS: u32 = 2 * HIGH as u32;
/// A file that would need more memory than this is not opened. A small file
/// can claim to be a huge picture.
const MOST_MEMORY: u64 = 400 * 1024 * 1024;

/// One picture, made small.
#[derive(Debug, Clone)]
pub struct Small {
    whole: Handle,
    /// Its middle, for the small place above the typing line. Cut here,
    /// because not every way of drawing keeps a picture inside its place.
    square: Handle,
}

/// What was read, by its path, and `None` for what can't be. A path that is
/// not in here at all is still being read.
pub type Pictures = HashMap<String, Option<Small>>;

/// Reads it and makes it small. Slow, so never on the window's own thread.
///
/// None if it is no picture or can not be opened.
pub fn small(path: &str) -> Option<Small> {
    let mut reader = ImageReader::open(Path::new(path))
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    // A phone writes down which way it was held.
    let turned = decoder.orientation().ok();
    let mut whole = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        whole.apply_orientation(turned);
    }
    if whole.width() > 2 * DOTS || whole.height() > DOTS {
        whole = whole.thumbnail(2 * DOTS, DOTS);
    }
    let side = whole.width().min(whole.height());
    let (left, top) = ((whole.width() - side) / 2, (whole.height() - side) / 2);
    let square = whole.crop_imm(left, top, side, side);
    Some(Small {
        whole: as_dots(whole),
        square: as_dots(square),
    })
}

/// Turns a picture into dots of red, green, blue and how solid they are, which
/// is what the toolkit draws.
fn as_dots(picture: DynamicImage) -> Handle {
    let dots = picture.into_rgba8();
    Handle::from_rgba(dots.width(), dots.height(), dots.into_raw())
}

/// Whose they are, in one line. A press on it shows all there is to know, when
/// there is more.
#[derive(Clone, Copy)]
pub struct Whose<'a> {
    credit: Option<&'a str>,
    /// Which answer opens and folds.
    folds: Option<i64>,
}

impl<'a> Whose<'a> {
    /// `credit` is the line itself, and `folds` is the number of the answer
    /// when there is more to know.
    pub fn new(credit: Option<&'a str>, folds: Option<i64>) -> Self {
        Self { credit, folds }
    }

    /// Returns the line, or None if there is nothing to say. It is a button
    /// only when there is more to know.
    pub fn line(self) -> Option<Element<'a, Message>> {
        let credit = self.credit?;
        let Some(answer) = self.folds else {
            return Some(text(credit).size(12).color(look::faint()).into());
        };
        let line = text(format!("{credit}  \u{203a}")).size(12);
        let line = button(line)
            .named(t!("window.about_the_picture"))
            .padding(0)
            .on_press(Message::ShowAll(answer))
            .style(|_, status| Style {
                text_color: match status {
                    Status::Hovered | Status::Pressed => look::ink(),
                    _ => look::faint(),
                },
                ..Style::default()
            });
        Some(line.into())
    }
}

/// Shows the pictures of an answer side by side, and each one opens with a
/// press. Whose they are stands right below.
///
/// Those that could not be read are left out. If that leaves none, a line says
/// that they were not kept. None if there were no pictures at all.
pub fn all<'a>(
    shown: &'a [InSight],
    read: &'a Pictures,
    whose: Whose<'a>,
) -> Option<Element<'a, Message>> {
    let there = shown
        .iter()
        .filter(|one| !matches!(read.get(&one.path), Some(None)));
    let each: Vec<Element<'a, Message>> = there.map(|one| of(one, read)).collect();
    let credit = whose.line();
    if each.is_empty() {
        let gone = text(t!("window.not_kept")).size(13).color(look::faint());
        return (!shown.is_empty()).then(|| column![gone].push(credit).spacing(6).into());
    }
    Some(
        column![row(each).spacing(10).wrap()]
            .push(credit)
            .spacing(6)
            .into(),
    )
}

/// Shows a picture above the typing line: small, with a round x on its corner
/// that takes it off again.
pub fn above_the_line<'a>(one: &'a InSight, read: &'a Pictures) -> Element<'a, Message> {
    const SIDE: f32 = 84.0;
    /// How far the x stands out over the corner.
    const OUT: f32 = 8.0;
    let inside: Element<'a, Message> = match read.get(&one.path) {
        Some(Some(small)) => image(small.square.clone())
            .content_fit(ContentFit::Contain)
            .width(SIDE)
            .height(SIDE)
            .border_radius(12.0)
            .into(),
        _ => a_place_for_it(SIDE, SIDE, 12),
    };
    let off = button(text("\u{00d7}").size(14).line_height(1.0).center())
        .named(t!("window_aloud.take_it_off", what = one.what))
        .padding(0)
        .width(22)
        .height(22)
        .on_press(Message::TakeOff(one.path.clone()))
        .style(|_, status| Style {
            background: Some(look::field().into()),
            text_color: match status {
                Status::Hovered | Status::Pressed => look::ink(),
                _ => look::faint(),
            },
            border: border::rounded(11).width(1).color(look::faint()),
            ..Style::default()
        });
    let picture = container(inside).padding(Padding::ZERO.top(OUT).right(OUT));
    let off = container(off).align_right(SIDE + OUT);
    stack![picture, off].into()
}

/// Shows the pictures that the person brought, on their side of the chat,
/// above what they said with it. None if there are none.
pub fn beside_their_words<'a>(
    brought: &'a [InSight],
    read: &'a Pictures,
) -> Option<Element<'a, Message>> {
    if brought.is_empty() {
        return None;
    }
    let each = brought.iter().map(|one| {
        let picture = the_picture(one, read);
        button(picture)
            .named(t!("window.picture_of", what = one.what))
            .padding(0)
            .on_press(Message::Pick(format!("open {}", one.path)))
            .style(|_, _| Style::default())
            .into()
    });
    let all = row(each).spacing(10).wrap().align_x(iced::Right);
    Some(container(all).align_right(Length::Fill).into())
}

/// An empty place of this size. It stands there until the picture was read, so
/// nothing jumps when it comes.
fn a_place_for_it<'a>(wide: f32, high: f32, round: u32) -> Element<'a, Message> {
    container(space().width(wide).height(high))
        .style(move |_| container::Style {
            background: Some(look::inset().into()),
            border: border::rounded(round),
            ..container::Style::default()
        })
        .into()
}

/// The picture itself, or an empty place while it is read, or a line that says
/// it is gone.
fn the_picture<'a>(one: &'a InSight, read: &'a Pictures) -> Element<'a, Message> {
    match read.get(&one.path) {
        Some(Some(small)) => image(small.whole.clone())
            .content_fit(ContentFit::Contain)
            .height(Length::Fixed(HIGH))
            .border_radius(12.0)
            .into(),
        Some(None) => text(t!("window.not_kept"))
            .size(13)
            .color(look::faint())
            .into(),
        None => a_place_for_it(HIGH * 1.4, HIGH, 12),
    }
}

/// A picture that opens with a press.
fn of<'a>(one: &'a InSight, read: &'a Pictures) -> Element<'a, Message> {
    let inside = the_picture(one, read);
    button(inside)
        .named(t!("window.picture_of", what = one.what))
        .padding(0)
        .on_press(Message::Say(format!("open {}", one.path)))
        .style(|_, _| Style::default())
        .into()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A big picture is made smaller and its square is cut from the middle. A
    /// file that is no picture gives None.
    #[test]
    fn a_big_one_gets_small_and_a_broken_one_is_left_out() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.png");
        DynamicImage::new_rgb8(2000, 1000).save(&path).unwrap();
        let path = path.to_string_lossy().into_owned();
        let size = |handle: &Handle| match handle {
            Handle::Rgba { width, height, .. } => (*width, *height),
            other => panic!("{other:?}"),
        };
        let one = small(&path).unwrap();
        assert_eq!(size(&one.whole), (880, 440));
        assert_eq!(size(&one.square), (440, 440));
        let broken = folder.path().join("b.png");
        std::fs::write(&broken, "\u{89}PNG no picture").unwrap();
        assert!(small(&broken.to_string_lossy()).is_none());
        let shown = [InSight {
            path: path.clone(),
            what: "Nothing".into(),
        }];
        let nobody = Whose::new(None, None);
        assert!(all(&[], &HashMap::new(), nobody).is_none());
        // Its place says that it was there once.
        assert!(all(&shown, &HashMap::from([(path, None)]), nobody).is_some());
    }
}

// END OF FILE
