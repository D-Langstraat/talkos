// ============================================================================
// File: talkos-core/src/core/assistant/your_boxes.rs
// Module: Your Data (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Delete my data", "export my data": the page with a box to tick for each kind
// of data that TalkOS keeps.
//
//   - Nothing is deleted from here. What is ticked becomes a command, `talkos
//     delete chats lists`, and it runs in Bash, where everybody can see it and
//     where it asks for their password itself.
//   - So Paco can open the page, and that's all.
//   - The boxes themselves are listed in core/boxes.rs. The page to export
//     leaves out the one that never leaves this computer.
// ============================================================================

use super::menu::{self, Kind, Row, Section};
use super::{Assistant, Reply};
use crate::core::boxes::{self, Bin};
use crate::core::{paths, stores};
use crate::t;

/// The two pages, one to delete data and one to export it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Page {
    Delete,
    Export,
}

/// All ten at once, for `talkos delete` and `talkos export`.
pub const EVERYTHING: &str = "everything";
/// One file with a passphrase, for `talkos export`.
pub const LOCKED: &str = "--locked";
/// Stands in the command of the button, and the window puts the words of the
/// ticked boxes there.
pub const TICKED: &str = "{ticked}";
/// Stands in the label of the button, and the window puts the number of ticked
/// boxes there.
pub const HOW_MANY: &str = "{many}";

impl Page {
    /// Both pages, for code that goes through all of them.
    pub(super) const ALL: [Self; 2] = [Self::Delete, Self::Export];

    /// Returns the name of the page inside the menu.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Delete => "delete-your-data",
            Self::Export => "export-your-data",
        }
    }

    /// Returns the start of the command that the page runs.
    fn command(self) -> &'static str {
        match self {
            Self::Delete => "talkos delete",
            Self::Export => "talkos export",
        }
    }

    /// Returns what somebody says to get to this page.
    fn say(self) -> &'static str {
        match self {
            Self::Delete => "delete my data",
            Self::Export => "export my data",
        }
    }

    /// Returns the title of the page, in the language of the person.
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Delete => t!("your_boxes.delete"),
            Self::Export => t!("your_boxes.export"),
        }
    }

    /// Returns the sentence that explains the page, in the language of the
    /// person.
    pub(super) fn note(self) -> &'static str {
        match self {
            Self::Delete => t!("your_boxes.delete_note"),
            Self::Export => t!("your_boxes.export_note"),
        }
    }

    /// Returns the menu row that opens this page.
    pub(super) fn leads_there(self) -> Row {
        let open = [(t!("menu.open_it"), self.name())];
        menu::row(self.title(), Kind::Opens, &open, None)
    }

    /// Returns the whole page as a tab that lies inside the privacy tab.
    pub(super) fn tab(self) -> menu::Tab {
        menu::Tab {
            inside: Some("privacy".to_string()),
            note: Some(self.note().to_string()),
            example: Some(self.say().to_string()),
            ..menu::tab(self.name(), self.title(), self.sections())
        }
    }

    /// Builds the rows of the page: one box for everything, one for each kind
    /// of data, for an export also one for the passphrase, and the button.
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
        // The window picks one: for one ticked box, for more, and for none.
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

/// Returns what stands at the end of the line of a box, like "41 chats". Empty
/// if it can't be counted or a number would say nothing.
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

/// Returns the text behind the small "i" of a box: what it holds, and every
/// file that it is kept in. Nothing is kept anywhere that isn't named there.
fn what_and_where(bin: &Bin) -> String {
    let mut places: Vec<String> = Vec::new();
    // The database is named for a box with tables or keys in it, and also for
    // one that names no file, because then it can be nowhere else.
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
    /// Answers "delete my data" or "export my data": a short reply that opens
    /// the page.
    pub(super) fn open_the_boxes(&self, page: Page) -> Reply {
        let mut reply = Reply::say(match page {
            Page::Delete => t!("your_boxes.tick_to_delete"),
            Page::Export => t!("your_boxes.tick_to_export"),
        });
        reply.menu = Some(page.name().to_string());
        reply
    }
}

// ============================================================================
// Testing
// ============================================================================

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

    /// The page to delete starts with no box ticked, and the page to export
    /// with all of them.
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

// END OF FILE
