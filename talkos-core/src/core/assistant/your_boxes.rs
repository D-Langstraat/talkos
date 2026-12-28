//! "Delete my data", "export my data": the page with ten boxes to tick.
//!
//! Nothing goes from here. What is ticked becomes a command, `talkos delete
//! chats lists`, and it runs in Bash where everybody can see it and where it
//! asks for their password itself. So he can open the page and that's all.

use super::menu::{self, Kind, Row, Section};
use super::{Assistant, Reply};
use crate::core::boxes::{self, Bin};
use crate::core::{paths, stores};
use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Page {
    Delete,
    Export,
}

/// All ten at once, for `talkos delete` and `talkos export`.
pub const EVERYTHING: &str = "everything";
/// One file with a passphrase, for `talkos export`.
pub const LOCKED: &str = "--locked";
/// Where the window puts what is ticked, and how many that are.
pub const TICKED: &str = "{ticked}";
pub const HOW_MANY: &str = "{many}";

impl Page {
    pub(super) const ALL: [Self; 2] = [Self::Delete, Self::Export];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Delete => "delete-your-data",
            Self::Export => "export-your-data",
        }
    }

    fn command(self) -> &'static str {
        match self {
            Self::Delete => "talkos delete",
            Self::Export => "talkos export",
        }
    }

    /// What somebody says for it.
    fn say(self) -> &'static str {
        match self {
            Self::Delete => "delete my data",
            Self::Export => "export my data",
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Delete => t!("your_boxes.delete"),
            Self::Export => t!("your_boxes.export"),
        }
    }

    pub(super) fn note(self) -> &'static str {
        match self {
            Self::Delete => t!("your_boxes.delete_note"),
            Self::Export => t!("your_boxes.export_note"),
        }
    }

    /// The line behind which the page is.
    pub(super) fn leads_there(self) -> Row {
        let open = [(t!("menu.open_it"), self.name())];
        menu::row(self.title(), Kind::Opens, &open, None)
    }

    pub(super) fn tab(self) -> menu::Tab {
        menu::Tab {
            inside: Some("privacy".to_string()),
            note: Some(self.note().to_string()),
            example: Some(self.say().to_string()),
            ..menu::tab(self.name(), self.title(), self.sections())
        }
    }

    fn sections(self) -> Vec<Section> {
        // Nothing is ticked where it goes for good, and all of it where it's
        // only copied.
        let ticked = match self {
            Self::Delete => 0,
            Self::Export => 1,
        };
        let tick = |label: &str, word: &str, inside: &str, now: usize| {
            menu::row(label, Kind::Tick, &[(inside, word)], Some(now))
        };
        let mut all = tick(t!("your_boxes.all"), EVERYTHING, "", ticked);
        if self == Self::Delete {
            all.about = Some(t!("your_boxes.all_means").to_string());
        }
        let theirs = boxes::ALL.iter().filter(|bin| match self {
            Self::Delete => true,
            Self::Export => bin.kind != boxes::STAYS_HERE,
        });
        let each = theirs.map(|bin| {
            let mut row = tick(bin.name(), bin.word, &how_much(bin), ticked);
            row.more = Some(what_and_where(bin));
            row
        });
        let mut sections = vec![
            menu::section("", vec![all]),
            menu::section("", each.collect()),
        ];
        if self == Self::Export {
            let locked = tick(t!("your_boxes.locked"), LOCKED, "", 0);
            sections.push(menu::section(
                "",
                vec![Row {
                    about: Some(t!("your_boxes.locked_means").to_string()),
                    ..locked
                }],
            ));
        }
        let line = ["$", self.command(), TICKED].join(" ");
        let button = |label: &str| (label.to_string(), line.clone());
        // For one, for more, and for none.
        let labels = match self {
            Self::Delete => [
                button(t!("your_boxes.delete_one")),
                button(&t!("your_boxes.delete_more", many = HOW_MANY)),
                button(t!("your_boxes.delete_none")),
            ],
            Self::Export => [
                button(t!("your_boxes.export_one")),
                button(&t!("your_boxes.export_more", many = HOW_MANY)),
                button(t!("your_boxes.export_none")),
            ],
        };
        let labels: Vec<(&str, &str)> = labels.iter().map(|(a, b)| (&**a, &**b)).collect();
        let button = menu::row("", Kind::DoTicked, &labels, None);
        sections.push(menu::section("", vec![button]));
        sections
    }
}

/// At the end of its line: "41 chats".
fn how_much(bin: &Bin) -> String {
    use boxes::Kind as Of;
    let Ok(inside) = boxes::counted(bin.kind) else {
        return String::new();
    };
    if inside.is_empty() {
        return t!("your_boxes.empty").to_string();
    }
    let n = inside.things;
    if n == 0 {
        return String::new();
    }
    match bin.kind {
        Of::Chats => t!("your_boxes.chats", count = n),
        Of::HowTheyTalk => t!("your_boxes.phrases", count = n),
        Of::AboutThem => t!("your_boxes.about_you", count = n),
        Of::Lists => t!("your_boxes.on_lists", count = n),
        Of::Commands => t!("your_boxes.commands", count = n),
        Of::Frustrations => t!("your_boxes.lines", count = n),
        Of::Lookups | Of::History | Of::Settings | Of::CloudKey => String::new(),
    }
}

/// Behind the small "i". Nothing is kept anywhere that isn't named there.
fn what_and_where(bin: &Bin) -> String {
    let mut places: Vec<String> = Vec::new();
    if !bin.tables.is_empty() || !bin.keys.is_empty() || bin.files.is_empty() {
        places.push(paths::friendly(&stores::at("memory.db")));
    }
    places.extend(
        bin.files
            .iter()
            .map(|name| paths::friendly(&stores::at(name))),
    );
    let settings = paths::config_dir();
    let of_settings = bin.settings.iter().map(|name| settings.join(name));
    places.extend(of_settings.map(|path| paths::friendly(&path)));
    format!("{}\n\n{}", bin.more(), places.join("\n"))
}

impl Assistant {
    pub(super) fn open_the_boxes(&self, page: Page) -> Reply {
        let mut reply = Reply::say(match page {
            Page::Delete => t!("your_boxes.tick_to_delete"),
            Page::Export => t!("your_boxes.tick_to_export"),
        });
        reply.menu = Some(page.name().to_string());
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window finds the ten of them, and the command knows each word.
    #[test]
    fn every_box_can_be_ticked() {
        for page in Page::ALL {
            let sections = page.sections();
            let rows = sections.iter().flat_map(|section| &section.rows);
            let ticks: Vec<&Row> = rows.filter(|row| row.kind == Kind::Tick).collect();
            for bin in &boxes::ALL {
                let there = ticks.iter().any(|row| row.choices[0].say == bin.word);
                let stays = page == Page::Export && bin.kind == boxes::STAYS_HERE;
                assert_eq!(there, !stays, "{}", bin.word);
            }
            assert_eq!(ticks[0].choices[0].say, EVERYTHING);
            let last = sections.last().and_then(|section| section.rows.last());
            let last = last.unwrap();
            assert_eq!((last.kind, last.choices.len()), (Kind::DoTicked, 3));
            assert!(last.choices[0].say.ends_with(TICKED));
        }
    }

    #[test]
    fn nothing_is_ticked_before_it_goes_for_good() {
        let is = |page: Page| -> Vec<Option<usize>> {
            let sections = page.sections();
            let rows = sections.into_iter().flat_map(|section| section.rows);
            let boxes =
                rows.filter(|row| row.kind == Kind::Tick && !row.choices[0].say.contains("--"));
            boxes.map(|row| row.now).collect()
        };
        assert!(is(Page::Delete).iter().all(|now| *now == Some(0)));
        assert!(is(Page::Export).iter().all(|now| *now == Some(1)));
    }
}
