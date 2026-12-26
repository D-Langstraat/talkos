//! Text that can be selected with the mouse, across everything in the window.
//!
//! The toolkit's own text can't be selected, and its input fields only one at
//! a time. Here every piece of text knows its place in the reading order, and
//! all of them share one selection, so dragging from one message into the next
//! works like on any page.

use std::cell::RefCell;
use std::rc::Rc;

use crate::{aloud, look, Message};
use iced::advanced::graphics::text::cosmic_text::{Affinity, Cursor};
use iced::advanced::text::{self, paragraph, Paragraph as _};
use iced::advanced::widget::{self, tree, Widget};
use iced::advanced::{layout, mouse, renderer, Clipboard, Layout, Renderer as _, Shell};
use iced::{alignment, Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, Theme};
use talkos_core::core::assistant::Link;

type Paragraph = <iced::Renderer as text::Renderer>::Paragraph;

/// Which piece: the place of its message from top to bottom, and the place in
/// the message.
pub type Piece = (i64, u8);

/// A place between two letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Spot {
    pub piece: Piece,
    pub line: usize,
    pub index: usize,
}

#[derive(Debug, Default)]
pub struct Selection {
    /// Where it was begun, and where it goes to now.
    ends: Option<(Spot, Spot)>,
    dragging: bool,
    /// The last press was on a piece of text.
    pub pressed: bool,
    /// The piece under the last press of the right button.
    pub under: Option<Piece>,
}

pub type Shared = Rc<RefCell<Selection>>;

impl Selection {
    pub fn clear(&mut self) {
        self.ends = None;
        self.dragging = false;
    }

    /// First and last, in reading order. None when nothing is selected.
    fn range(&self) -> Option<(Spot, Spot)> {
        let (a, b) = self.ends?;
        (a != b).then(|| (a.min(b), a.max(b)))
    }

    pub fn is_empty(&self) -> bool {
        self.range().is_none()
    }

    pub fn select_all(&mut self, first: Piece, last: Piece) {
        self.ends = Some((
            Spot {
                piece: first,
                line: 0,
                index: 0,
            },
            Spot {
                piece: last,
                line: usize::MAX,
                index: usize::MAX,
            },
        ));
    }

    /// The part of a piece that is selected.
    fn part_of(&self, piece: Piece) -> Option<((usize, usize), (usize, usize))> {
        let (from, to) = self.range()?;
        if piece < from.piece || piece > to.piece {
            return None;
        }
        let start = match piece == from.piece {
            true => (from.line, from.index),
            false => (0, 0),
        };
        let end = match piece == to.piece {
            true => (to.line, to.index),
            false => (usize::MAX, usize::MAX),
        };
        Some((start, end))
    }

    /// What is selected, given all pieces in reading order.
    pub fn text<'a>(&self, pieces: impl Iterator<Item = (Piece, &'a str)>) -> String {
        let mut all = String::new();
        let mut before: Option<Piece> = None;
        for (piece, text) in pieces {
            let Some((from, to)) = self.part_of(piece) else {
                continue;
            };
            let part = cut(text, from, to);
            if part.is_empty() {
                continue;
            }
            if let Some(before) = before {
                // Another message stands apart from this one.
                all.push_str(if before.0 == piece.0 { "\n" } else { "\n\n" });
            }
            all.push_str(&part);
            before = Some(piece);
        }
        all
    }
}

/// From one line and letter to another.
fn cut(text: &str, from: (usize, usize), to: (usize, usize)) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let at = |line: &str, index: usize| {
        let mut index = index.min(line.len());
        while !line.is_char_boundary(index) {
            index -= 1;
        }
        index
    };
    lines
        .iter()
        .enumerate()
        .filter(|(i, _)| (from.0..=to.0).contains(i))
        .map(|(i, line)| {
            let start = if i == from.0 { at(line, from.1) } else { 0 };
            let end = if i == to.0 {
                at(line, to.1)
            } else {
                line.len()
            };
            line.get(start..end).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The word around a letter, with what belongs to a path or a command in it.
fn word_at(line: &str, index: usize) -> (usize, usize) {
    let joins = |c: char| c.is_alphanumeric() || "_-./~'\u{2019}@:".contains(c);
    let index = index.min(line.len());
    let (before, after) = line.split_at_checked(index).unwrap_or((line, ""));
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| joins(*c))
        .last()
        .map_or(index, |(i, _)| i);
    let end = after
        .char_indices()
        .find(|(_, c)| !joins(*c))
        .map_or(line.len(), |(i, _)| index + i);
    // A full stop ends the sentence, not the word.
    let word = line.get(start..end).unwrap_or_default();
    (start, start + word.trim_end_matches(['.', ':', '\'']).len())
}

/// A word that can be pressed: its line, from which letter to which, and what
/// pressing it says.
struct Pressable {
    line: usize,
    from: usize,
    to: usize,
    say: String,
}

/// Where the last `words` in a text are.
fn last_of(text: &str, words: &str) -> Option<(usize, usize, usize)> {
    let at = text.rfind(words).filter(|_| !words.is_empty())?;
    let before = &text[..at];
    let line = before.matches('\n').count();
    let from = at - before.rfind('\n').map_or(0, |end| end + 1);
    (!words.contains('\n')).then_some((line, from, from + words.len()))
}

pub struct Words<'a> {
    text: &'a str,
    links: Vec<Pressable>,
    piece: Piece,
    selection: Shared,
    size: f32,
    font: Font,
    color: Color,
    width: Length,
    mark: Color,
}

pub fn words<'a>(text: &'a str, piece: Piece, selection: &Shared) -> Words<'a> {
    Words {
        text,
        links: Vec::new(),
        piece,
        selection: Rc::clone(selection),
        size: 16.0,
        font: look::font(),
        color: Color::WHITE,
        width: Length::Fill,
        mark: Color {
            a: 0.35,
            ..look::accent()
        },
    }
}

impl Words<'_> {
    /// These words can be pressed, each at the last place where it stands.
    pub fn links(mut self, links: &[Link]) -> Self {
        let found = links.iter().filter_map(|link| {
            let (line, from, to) = last_of(self.text, &link.words)?;
            let say = link.say.clone();
            Some(Pressable {
                line,
                from,
                to,
                say,
            })
        });
        self.links = found.collect();
        self
    }

    /// The word that can be pressed under a point.
    fn link_at(&self, paragraph: &Paragraph, bounds: Rectangle, point: Point) -> Option<usize> {
        (0..self.links.len()).find(|at| {
            let places = self.places_of(paragraph, bounds, &self.links[*at]);
            places.iter().any(|place| place.contains(point))
        })
    }

    /// Where it stands on the screen. A word that breaks over two lines has
    /// two places.
    fn places_of(
        &self,
        paragraph: &Paragraph,
        bounds: Rectangle,
        link: &Pressable,
    ) -> Vec<Rectangle> {
        let from = Cursor::new_with_affinity(link.line, link.from, Affinity::Before);
        let to = Cursor::new_with_affinity(link.line, link.to, Affinity::After);
        let runs = paragraph.buffer().layout_runs();
        runs.filter_map(|run| {
            let (x, width) = run.highlight(from, to)?;
            (width > 0.0).then_some(Rectangle {
                x: bounds.x + x,
                y: bounds.y + run.line_top,
                width,
                height: run.line_height,
            })
        })
        .collect()
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Only as wide as its longest line, for a bubble.
    pub fn shrunk(mut self) -> Self {
        self.width = Length::Shrink;
        self
    }

    pub fn font(mut self, font: Font) -> Self {
        self.font = font;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Where a point is in the text. Points outside count as the nearest edge.
    fn spot(&self, paragraph: &Paragraph, bounds: Rectangle, point: Point) -> Spot {
        let y = (point.y - bounds.y).clamp(0.0, (bounds.height - 1.0).max(0.0));
        let x = (point.x - bounds.x).clamp(0.0, bounds.width);
        let hit = paragraph.buffer().hit(x, y).unwrap_or_default();
        Spot {
            piece: self.piece,
            line: hit.line,
            index: hit.index,
        }
    }
}

#[derive(Default)]
struct State {
    paragraph: paragraph::Plain<Paragraph>,
    last: Option<mouse::Click>,
}

impl Widget<Message, Theme, iced::Renderer> for Words<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        widget::text::layout(
            &mut state.paragraph,
            renderer,
            limits,
            self.text,
            widget::text::Format {
                width: self.width,
                height: Length::Shrink,
                size: Some(Pixels(self.size)),
                font: Some(self.font),
                line_height: text::LineHeight::default(),
                align_x: text::Alignment::Default,
                align_y: alignment::Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: text::Wrapping::WordOrGlyph,
            },
        )
    }

    /// For whoever hears the window.
    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        _renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        operation.text(None, layout.bounds(), self.text);
        let paragraph = tree.state.downcast_ref::<State>().paragraph.raw();
        for link in &self.links {
            for place in self.places_of(paragraph, layout.bounds(), link) {
                let word = &self.text.split('\n').nth(link.line).unwrap_or_default();
                let says = Message::Say(link.say.clone());
                aloud::a_button(operation, place, &word[link.from..link.to], says);
            }
        }
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(visible) = bounds.intersection(viewport) else {
            return;
        };
        let paragraph = tree.state.downcast_ref::<State>().paragraph.raw();
        if let Some((from, to)) = self.selection.borrow().part_of(self.piece) {
            let from = Cursor::new_with_affinity(from.0, from.1, Affinity::Before);
            let to = Cursor::new_with_affinity(to.0, to.1, Affinity::After);
            for run in paragraph.buffer().layout_runs() {
                let Some((x, width)) = run.highlight(from, to) else {
                    continue;
                };
                let line = Rectangle {
                    x: bounds.x + x,
                    y: bounds.y + run.line_top,
                    width,
                    height: run.line_height,
                };
                if let Some(line) = line.intersection(&visible) {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: line,
                            ..renderer::Quad::default()
                        },
                        self.mark,
                    );
                }
            }
        }
        // Clipped to its own bounds: a letter that sticks out by a part of a
        // pixel would stay behind as a dot when the text moves on, because
        // only the bounds are drawn again.
        let own = Rectangle::new(bounds.position(), paragraph.min_bounds());
        if let Some(clip) = own.intersection(&visible) {
            text::Renderer::fill_paragraph(
                renderer,
                paragraph,
                bounds.position(),
                self.color,
                clip,
            );
        }
        for link in &self.links {
            for place in self.places_of(paragraph, bounds, link) {
                let Some(clip) = place.intersection(&visible) else {
                    continue;
                };
                // Over the same letters, so a thin edge of the old color would
                // show without this.
                for _ in 0..2 {
                    text::Renderer::fill_paragraph(
                        renderer,
                        paragraph,
                        bounds.position(),
                        look::link(),
                        clip,
                    );
                }
                let line = Rectangle {
                    y: place.y + place.height * 0.86,
                    height: 1.0,
                    ..place
                };
                if let Some(line) = line
                    .intersection(&visible)
                    .filter(|_| cursor.is_over(place))
                {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: line,
                            ..renderer::Quad::default()
                        },
                        look::link(),
                    );
                }
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let paragraph = tree.state.downcast_ref::<State>().paragraph.raw();
        let over = cursor.position_over(layout.bounds());
        if over.is_some_and(|point| self.link_at(paragraph, layout.bounds(), point).is_some()) {
            return mouse::Interaction::Pointer;
        }
        match cursor.is_over(layout.bounds()) {
            true => mouse::Interaction::Text,
            false => mouse::Interaction::default(),
        }
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Event::Mouse(event) = event else {
            return;
        };
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        match event {
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let Some(point) = cursor.position_over(bounds) else {
                    return;
                };
                let spot = self.spot(state.paragraph.raw(), bounds, point);
                let click = mouse::Click::new(point, mouse::Button::Left, state.last);
                let line = self.text.split('\n').nth(spot.line).unwrap_or_default();
                let (from, to) = match click.kind() {
                    mouse::click::Kind::Single => (spot.index, spot.index),
                    mouse::click::Kind::Double => word_at(line, spot.index),
                    mouse::click::Kind::Triple => (0, line.len()),
                };
                state.last = Some(click);
                let mut selection = self.selection.borrow_mut();
                selection.ends = Some((
                    Spot {
                        index: from,
                        ..spot
                    },
                    Spot { index: to, ..spot },
                ));
                selection.dragging = click.kind() == mouse::click::Kind::Single;
                selection.pressed = true;
                shell.request_redraw();
            }
            mouse::Event::ButtonPressed(mouse::Button::Right) => {
                if cursor.is_over(bounds) {
                    self.selection.borrow_mut().under = Some(self.piece);
                }
            }
            // The pieces hear this from top to bottom, so the last one that
            // starts above the pointer is the one it is in, or just below.
            mouse::Event::CursorMoved { .. } => {
                let mut selection = self.selection.borrow_mut();
                let Some(point) = cursor.position().filter(|_| selection.dragging) else {
                    return;
                };
                if point.y >= bounds.y {
                    let spot = self.spot(state.paragraph.raw(), bounds, point);
                    let below = point.y > bounds.y + bounds.height;
                    let head = match below {
                        // Past its end: all of it.
                        true => Spot {
                            line: usize::MAX,
                            index: usize::MAX,
                            ..spot
                        },
                        false => spot,
                    };
                    if let Some((_, to)) = &mut selection.ends {
                        if *to != head {
                            *to = head;
                            shell.request_redraw();
                        }
                    }
                }
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) => {
                self.selection.borrow_mut().dragging = false;
                // Pulled over to select it is no press.
                let still = self.selection.borrow().is_empty();
                let pressed = cursor
                    .position_over(bounds)
                    .filter(|_| still)
                    .and_then(|point| self.link_at(state.paragraph.raw(), bounds, point));
                if let Some(at) = pressed {
                    shell.publish(Message::Say(self.links[at].say.clone()));
                }
            }
            _ => {}
        }
    }
}

impl<'a> From<Words<'a>> for Element<'a, Message> {
    fn from(words: Words<'a>) -> Self {
        Element::new(words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select(from: (Piece, usize, usize), to: (Piece, usize, usize)) -> Selection {
        let spot = |(piece, line, index)| Spot { piece, line, index };
        Selection {
            ends: Some((spot(from), spot(to))),
            ..Selection::default()
        }
    }

    const TALK: [(Piece, &str); 4] = [
        ((-2, 0), "how big is it"),
        ((-2, 1), "Two lines.\nThe second."),
        ((-1, 0), "hello"),
        ((-1, 1), "Hey. Größe."),
    ];

    #[test]
    fn copies_across_lines_and_messages() {
        let within = select(((-2, 1), 0, 4), ((-2, 1), 1, 3));
        assert_eq!(within.text(TALK.into_iter()), "lines.\nThe");
        let across = select(((-2, 1), 1, 4), ((-1, 1), 0, 4));
        assert_eq!(across.text(TALK.into_iter()), "second.\n\nhello\nHey.");
        // Dragged upwards it is the same text.
        let upwards = select(((-1, 1), 0, 4), ((-2, 1), 1, 4));
        assert_eq!(upwards.text(TALK.into_iter()), "second.\n\nhello\nHey.");
        assert!(select(((-1, 1), 0, 4), ((-1, 1), 0, 4)).is_empty());
    }

    #[test]
    fn all_of_it_and_never_half_a_letter() {
        let mut all = Selection::default();
        all.select_all((-2, 0), (-1, 1));
        assert!(all.text(TALK.into_iter()).starts_with("how big is it\nTwo"));
        assert!(all.text(TALK.into_iter()).ends_with("Größe."));
        assert_eq!(cut("Größe", (0, 0), (0, 3)), "Gr");
    }

    #[test]
    fn a_link_is_the_last_of_its_words() {
        let text = "The cloud is far.\nOr use a cloud model.";
        assert_eq!(last_of(text, "cloud"), Some((1, 9, 14)));
        assert_eq!(last_of(text, "sun"), None);
        assert_eq!(last_of(text, ""), None);
    }

    #[test]
    fn a_double_click_takes_a_path_and_no_full_stop() {
        let line = "It's in ~/Documents/taxes. Open it?";
        let (from, to) = word_at(line, 12);
        assert_eq!(&line[from..to], "~/Documents/taxes");
        let (from, to) = word_at(line, line.len() - 2);
        assert_eq!(&line[from..to], "it");
    }
}
