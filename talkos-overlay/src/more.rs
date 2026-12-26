//! The small "i" beside a name in the menu, for people who want to know more.
//!
//! What it says lies over the page, right under the "i", and moves nothing.
//! It comes with a press and never by itself, however long the mouse rests
//! there.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, tree, Operation, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::widget::{container, text};
use iced::{Element, Event, Length, Padding, Point, Rectangle, Renderer, Size, Theme, Vector};

use crate::aloud::button;
use crate::{look, menu, Message};
use talkos_core::t;

const BROAD: f32 = 400.0;
const GAP: f32 = 6.0;

/// The "i" after a name. `here` is where the keys are, and `says` is there
/// while it is open.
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

struct More<'a> {
    mark: Element<'a, Message>,
    card: Option<Element<'a, Message>>,
    row: usize,
}

impl Widget<Message, Theme, Renderer> for More<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn children(&self) -> Vec<widget::Tree> {
        let card = self.card.iter();
        std::iter::once(&self.mark)
            .chain(card)
            .map(widget::Tree::new)
            .collect()
    }

    fn diff(&self, tree: &mut widget::Tree) {
        let all: Vec<&Element<'_, Message>> =
            std::iter::once(&self.mark).chain(&self.card).collect();
        tree.diff_children(&all);
    }

    fn size(&self) -> Size<Length> {
        self.mark.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let mark = self.mark.as_widget_mut();
        mark.layout(&mut tree.children[0], renderer, limits)
    }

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

struct Card<'a, 'b> {
    card: &'b mut Element<'a, Message>,
    tree: &'b mut widget::Tree,
    mark: Rectangle,
    row: usize,
}

impl overlay::Overlay<Message, Theme, Renderer> for Card<'_, '_> {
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

/// Under the mark, or above it where there is no room, and always inside.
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

#[cfg(test)]
mod tests {
    use super::*;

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
