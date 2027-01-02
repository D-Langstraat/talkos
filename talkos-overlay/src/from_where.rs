//! Where an answer about the world is from: one small line under it with the
//! name of the site. A press opens the page. With more than one, the number
//! behind it shows the others.

use iced::widget::button::{Status, Style};
use iced::widget::{column, row};
use iced::{border, Background, Element, Padding};
use talkos_core::core::assistant::FromWhere;
use talkos_core::core::text::shorten;
use talkos_core::t;

use crate::aloud::button;
use crate::look::{self, text};
use crate::Message;

const LONGEST_TITLE: usize = 70;

/// `place` is the answer it belongs to, and `open` that all pages are shown.
pub fn line(pages: &[FromWhere], place: i64, open: bool) -> Option<Element<'static, Message>> {
    let (first, others) = pages.split_first()?;
    let name = t!("window.open_the_source", site = first.host);
    let mut line = row![tag(&first.host, name, to(first))].spacing(4);
    if !others.is_empty() {
        let (says, name) = match open {
            true => ("\u{2212}".to_string(), t!("window.fold").to_string()),
            false => (
                format!("+{}", others.len()),
                t!("window.more_sources", count = others.len()),
            ),
        };
        line = line.push(tag(&says, name, Message::Sources(place)));
    }
    let shown = pages
        .iter()
        .filter(|_| open && !others.is_empty())
        .map(|page| {
            let title = match page.title.trim() {
                "" => page.host.clone(),
                title => format!("{} · {}", shorten(title, LONGEST_TITLE), page.host),
            };
            let name = t!("window.open_the_source", site = page.host);
            tag(&title, name, to(page))
        });
    Some(column![line].extend(shown).spacing(4).into())
}

/// It opens like anything else that he opens, and isn't written into the chat.
fn to(page: &FromWhere) -> Message {
    Message::Pick(format!("open {}", page.address))
}

fn tag(says: &str, name: String, pressed: Message) -> Element<'static, Message> {
    button(text(says.to_string()).size(12))
        .named(&name)
        .padding(Padding::from([2, 8]))
        .on_press(pressed)
        .style(|_, status| {
            let on = matches!(status, Status::Hovered | Status::Pressed);
            Style {
                text_color: if on { look::ink() } else { look::faint() },
                background: Some(Background::Color(look::inset())),
                border: border::rounded(9),
                ..Style::default()
            }
        })
        .into()
}

/// While an answer comes in, the numbers of its pages stand in it, like "[2]".
/// They become the line under it, so nobody has to see them.
pub fn take_out_numbers(words: &mut String) {
    let mut from = 0;
    while let Some(start) = words[from..].find('[').map(|at| from + at) {
        from = start + 1;
        let Some(length) = words[from..].find(']') else {
            return;
        };
        let inside = &words[from..from + length];
        let is_number = (1..=2).contains(&length) && inside.bytes().all(|b| b.is_ascii_digit());
        if is_number && words[..start].ends_with([' ', '.', '"']) {
            words.replace_range(start..=from + length, "");
            from = start;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::take_out_numbers;

    #[test]
    fn the_numbers_of_pages_arent_seen() {
        for (comes, seen) in [
            ("It was in 1908 [1][12].", "It was in 1908 ."),
            ("In 1908. [1]", "In 1908. "),
            ("Still coming [1", "Still coming [1"),
            ("a[1] stays, [see] too", "a[1] stays, [see] too"),
        ] {
            let mut words = comes.to_string();
            take_out_numbers(&mut words);
            assert_eq!(words, seen);
        }
    }
}
