// ============================================================================
// File: talkos-overlay/src/more.rs
// Module: More (the small "i" in the menu)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The small "i" beside a name in the menu, for people who want to know more.
//
//   - What it says lies over the page, right under the "i", and moves nothing.
//   - It comes with a press and never by itself, however long the mouse rests
//     there.
//   - How: the toolkit lets a widget have an "overlay", a part that is drawn
//     on top of everything else. `More` is the "i", and `Card` is that part.
// ============================================================================

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, tree, Operation, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::widget::{container, text};
use iced::{Element, Event, Length, Padding, Point, Rectangle, Renderer, Size, Theme, Vector};

use crate::aloud::button;
use crate::{look, menu, Message};
use talkos_core::t;

/// How wide the card gets at most.
const BROAD: f32 = 400.0;
/// Room between the card and the "i", and between the card and the edge.
const GAP: f32 = 6.0;

/// Returns the "i" for the line of the menu with this number.
///
/// `name` is what stands before it, `here` says whether the keys are on it,
/// and `says` is the text of the card, which is there only while it is open.
pub fn more<'a>(name: &str, row: usize, here: bool, says: Option<&'a str>) -> Element<'a, Message> {
    let open = says.is_some();
    let mark = button(
        container(text("i").size(11))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
    )
    .named(t!("window_menu.more_about", name = look::word(name)))
    .on(open)
    .here(here)
    .width(17)
    .height(17)
    .padding(0)
    .on_press(Message::Explain(row))
    .style(move |_, status| menu::small_round(open || here, status));
    let card = says.map(|says| {
        container(text(says).size(13).color(look::ink()))
            .padding(Padding::from([10, 14]))
            .max_width(BROAD)
            .style(|_| menu::raised(10))
            .into()
    });
    Element::new(More {
        mark: mark.into(),
        card,
        row,
    })
}

/// The "i", and the card while it is open.
struct More<'a> {
    mark: Element<'a, Message>,
    card: Option<Element<'a, Message>>,
    row: usize,
}

impl Widget<Message, Theme, Renderer> for More<'_> {
    /// It keeps nothing in the toolkit's memory for itself.
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    /// The memory of its parts: first the "i", then the card if there is one.
    /// The functions below count on that order.
    fn children(&self) -> Vec<widget::Tree> {
        let card = self.card.iter();
        std::iter::once(&self.mark)
            .chain(card)
            .map(widget::Tree::new)
            .collect()
    }

    /// Brings that memory up to date when the card came or went.
    fn diff(&self, tree: &mut widget::Tree) {
        let all: Vec<&Element<'_, Message>> =
            std::iter::once(&self.mark).chain(&self.card).collect();
        tree.diff_children(&all);
    }

    /// It takes only the room of the "i".
    fn size(&self) -> Size<Length> {
        self.mark.as_widget().size()
    }

    /// Lays out the "i". The card is laid out on its own, further below.
    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let mark = self.mark.as_widget_mut();
        mark.layout(&mut tree.children[0], renderer, limits)
    }

    /// Hands on what goes through the window, for example for a screen reader.
    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let mark = self.mark.as_widget_mut();
        mark.operate(&mut tree.children[0], layout, renderer, operation);
    }

    /// Draws the "i".
    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let (mark, tree) = (self.mark.as_widget(), &tree.children[0]);
        mark.draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    /// Hands on what the mouse and the keys do.
    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let (mark, tree) = (self.mark.as_widget_mut(), &mut tree.children[0]);
        mark.update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    /// Which shape the mouse pointer has over it.
    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let (mark, tree) = (self.mark.as_widget(), &tree.children[0]);
        mark.mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    /// Returns the card that lies over the page, or None while it is closed.
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        _renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let card = self.card.as_mut()?;
        let mark = layout.bounds();
        // Scrolled out of sight, and so is what it says.
        viewport.intersection(&mark)?;
        Some(overlay::Element::new(Box::new(Card {
            card,
            tree: tree.children.get_mut(1)?,
            mark: mark + translation,
            row: self.row,
        })))
    }
}

/// The open card. `mark` is where its "i" is in the window.
struct Card<'a, 'b> {
    card: &'b mut Element<'a, Message>,
    tree: &'b mut widget::Tree,
    mark: Rectangle,
    row: usize,
}

impl overlay::Overlay<Message, Theme, Renderer> for Card<'_, '_> {
    /// Lays out the card and moves it to its place. `bounds` is the size of
    /// the window.
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let room = Size::new(bounds.width - 2.0 * GAP, bounds.height - 2.0 * GAP);
        let limits = layout::Limits::new(Size::ZERO, room);
        let card = self.card.as_widget_mut();
        let node = card.layout(self.tree, renderer, &limits);
        let to = place(self.mark, node.size(), bounds);
        node.move_to(to)
    }

    /// A press anywhere puts it away. One on its "i" does that by itself, and
    /// it is seen here, in the same breath: told from outside, a quick tap
    /// opened it and closed it again.
    fn update(
        &mut self,
        event: &Event,
        _layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let pressed = matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_)));
        if pressed && !cursor.is_over(self.mark) {
            shell.publish(Message::Explained(self.row));
        }
    }

    /// Draws the card.
    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let all = Rectangle::with_size(Size::INFINITE);
        let card = self.card.as_widget();
        card.draw(self.tree, renderer, theme, style, layout, cursor, &all);
    }
}

/// Returns where the corner of the card goes: under the mark, or above it
/// where there is no room, and always inside of the window.
fn place(mark: Rectangle, card: Size, window: Size) -> Point {
    let under = mark.y + mark.height + GAP;
    let y = match under + card.height + GAP <= window.height {
        true => under,
        false => mark.y - GAP - card.height,
    };
    let last = window.width - card.width - GAP;
    Point::new(
        (mark.x - 2.0 * GAP).min(last).max(GAP),
        y.min(window.height - card.height - GAP).max(GAP),
    )
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// In the corners and in the middle of a window the card fits in and does
    /// not lie on its "i".
    #[test]
    fn it_stays_inside_and_never_covers_its_mark() {
        let window = Size::new(660.0, 500.0);
        let card = Size::new(400.0, 90.0);
        for y in [60.0, 240.0, 470.0] {
            for x in [30.0, 200.0, 620.0] {
                let mark = Rectangle::new(Point::new(x, y), Size::new(17.0, 17.0));
                let at = Rectangle::new(place(mark, card, window), card);
                assert!(at.x >= 0.0 && at.x + at.width <= window.width, "{at:?}");
                assert!(at.y >= 0.0 && at.y + at.height <= window.height, "{at:?}");
                assert!(at.intersection(&mark).is_none(), "{mark:?} {at:?}");
            }
        }
    }
}

// END OF FILE
