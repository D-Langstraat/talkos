//! A picture in an answer, small. A press opens it.

use std::collections::HashMap;
use std::path::Path;

use iced::widget::image::Handle;
use iced::widget::{column, container, image, row, space, text};
use iced::{border, ContentFit, Element, Length};
use image_files::{DynamicImage, ImageDecoder, ImageReader, Limits};
use talkos_core::core::assistant::InSight;
use talkos_core::t;

use iced::widget::button::Style;

use crate::aloud::button;
use crate::{look, Message};

/// As high as it gets in the window.
const HIGH: f32 = 220.0;
/// Twice that, for a screen with small dots.
const DOTS: u32 = 2 * HIGH as u32;
const MOST_MEMORY: u64 = 400 * 1024 * 1024;

/// What was read, and `None` for what can't be.
pub type Pictures = HashMap<String, Option<Handle>>;

/// Reads it and makes it small. Slow, so never on the window's own thread.
pub fn small(path: &str) -> Option<Handle> {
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
    let dots = whole.into_rgba8();
    Some(Handle::from_rgba(
        dots.width(),
        dots.height(),
        dots.into_raw(),
    ))
}

/// Side by side, and each one opens with a press. Whose they are stands right
/// below.
pub fn all<'a>(
    shown: &'a [InSight],
    read: &'a Pictures,
    credit: Option<&'a str>,
) -> Option<Element<'a, Message>> {
    // What can't be read has its name in the answer, and that is enough.
    let there = shown
        .iter()
        .filter(|one| !matches!(read.get(&one.path), Some(None)));
    let each: Vec<Element<'a, Message>> = there.map(|one| of(one, read)).collect();
    let credit = credit.map(|from| text(from).size(12).color(look::faint()));
    if each.is_empty() {
        return credit.filter(|_| !shown.is_empty()).map(Into::into);
    }
    Some(
        column![row(each).spacing(10).wrap()]
            .push(credit)
            .spacing(6)
            .into(),
    )
}

fn of<'a>(one: &'a InSight, read: &'a Pictures) -> Element<'a, Message> {
    let inside: Element<'a, Message> = match read.get(&one.path) {
        Some(Some(handle)) => image(handle.clone())
            .content_fit(ContentFit::Contain)
            .height(Length::Fixed(HIGH))
            .border_radius(8.0)
            .into(),
        // Its place is kept, so nothing jumps when it comes.
        _ => container(space().width(HIGH * 1.4).height(HIGH))
            .style(|_| container::Style {
                background: Some(look::inset().into()),
                border: border::rounded(8),
                ..container::Style::default()
            })
            .into(),
    };
    button(inside)
        .named(t!("window.picture_of", what = one.what))
        .padding(0)
        .on_press(Message::Say(format!("open {}", one.path)))
        .style(|_, _| Style::default())
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_one_gets_small_and_a_broken_one_is_left_out() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.png");
        DynamicImage::new_rgb8(2000, 1000).save(&path).unwrap();
        let path = path.to_string_lossy().into_owned();
        match small(&path) {
            Some(Handle::Rgba { width, height, .. }) => {
                assert_eq!((width, height), (880, 440));
            }
            other => panic!("{other:?}"),
        }
        let broken = folder.path().join("b.png");
        std::fs::write(&broken, "\u{89}PNG no picture").unwrap();
        assert!(small(&broken.to_string_lossy()).is_none());
        let shown = [InSight {
            path: path.clone(),
            what: "Nothing".into(),
        }];
        assert!(all(&shown, &HashMap::from([(path, None)]), None).is_none());
    }
}
