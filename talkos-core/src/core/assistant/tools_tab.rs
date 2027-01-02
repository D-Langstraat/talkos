// ============================================================================
// File: talkos-core/src/core/assistant/tools_tab.rs
// Module: Skills and Tools (two tabs of the settings)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Shows what Paco can do, and what the AI that answers gets to read about his
// tools. Each tool has a switch.
//
//   - The skills are the same pages that "help" opens. They are made from one
//     list, so no copy has to be kept by hand.
//   - The tools come from the list that the AI itself gets. A tool that is
//     added to it later stands here without anybody doing something for it.
//   - A tool that is off is gone from what the AI reads. That also makes room.
//   - Before one goes off they hear what they lose by it. Turning it on again
//     asks nothing.
//   - No AI can turn one on again by itself: a longer list of what is off
//     counts as stricter (see permissions.rs).
// ============================================================================

use super::abilities;
use super::blanks;
use super::engine::{Assistant, Pending, Session};
use super::help_menu;
use super::menu::{self, Choice, Kind, Row, Tab};
use super::reply::Reply;
use super::with_tools::{self, CHANGE_SETTING, DO_IT, OPEN, READ_FILE, SEARCH_FILES, TERMINAL};
use crate::core::lang;
use crate::t;

// ============================================================================
// Data Structures
// ============================================================================

/// The names of the two tabs, the same in every language.
pub(super) const SKILLS: &str = "skills";
pub(super) const TOOLS: &str = "tools";

/// Tools that much else leans on. Their warning says more, and the switch is
/// theirs all the same.
const BASIC: &[&str] = &[
    DO_IT,
    OPEN,
    CHANGE_SETTING,
    SEARCH_FILES,
    TERMINAL,
    READ_FILE,
];

/// What they want with one tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum To {
    /// They said so, and hear first what that means.
    Off,
    /// They read the warning and said it again.
    OffForSure,
    On,
}

/// One tool, by its name in the code, and what happens with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Wish {
    tool: &'static str,
    to: To,
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// What a tool is called here, for people.
fn called(tool: &str) -> &'static str {
    lang::named("tool_names", tool)
}

/// The words on a button that switch a tool.
fn words_for(tool: &str, to: To) -> String {
    let to = match to {
        To::Off => "off",
        To::OffForSure => "off for sure",
        To::On => "on",
    };
    ["turn the tool ", tool, " ", to].concat()
}

/// The name of the page behind a tool, the same in every language.
fn page_of(tool: &str) -> String {
    ["tool ", tool].concat()
}

// ============================================================================
// Public API
// ============================================================================

/// "Turn the music tool off", "switch the tool do_it on". The word "tool" has
/// to be in it: "turn the music off" is about what is playing.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let low = low.trim().trim_end_matches(['.', '!']);
    let rest = low
        .strip_prefix("turn ")
        .or_else(|| low.strip_prefix("switch "))?;
    let ends = [
        (" off for sure", To::OffForSure),
        (" off", To::Off),
        (" on again", To::On),
        (" back on", To::On),
        (" on", To::On),
    ];
    let starts = [("off ", To::Off), ("on ", To::On)];
    let ends = ends
        .iter()
        .find_map(|(end, to)| Some((rest.strip_suffix(end)?, *to)));
    let (rest, to) = ends.or_else(|| {
        let mut starts = starts.iter();
        starts.find_map(|(start, to)| Some((rest.strip_prefix(start)?, *to)))
    })?;
    let rest = rest.strip_prefix("the ").unwrap_or(rest);
    let name = rest
        .strip_prefix("tool ")
        .or_else(|| rest.strip_suffix(" tool"))?
        .trim();
    let is_it = |tool: &&&str| **tool == name || called(tool).to_lowercase() == name;
    let names: Vec<&'static str> = with_tools::names().collect();
    let tool = names.iter().find(is_it)?;
    Some(Wish { tool, to })
}

/// The tab with the skills and the page of each group behind it.
pub(super) fn skills() -> Vec<Tab> {
    let (rows, mut pages) = help_menu::skill_pages(SKILLS);
    let first = Tab {
        note: Some(t!("tools_tab.skills_note").to_string()),
        example: Some(t!("tools_tab.say_for_skills").to_string()),
        ..menu::tab(
            SKILLS,
            t!("tools_tab.skills"),
            vec![menu::section("", rows)],
        )
    };
    pages.insert(0, first);
    pages
}

/// The page behind each tool: exactly what the AI gets to read about it, and
/// the skills that it is for.
pub(super) fn pages() -> Vec<Tab> {
    let page = |tool: &'static str| {
        let exactly = with_tools::as_the_ai_reads_it(tool).unwrap_or_default();
        let skills: Vec<Row> = abilities::behind(tool)
            .map(|(what, say)| menu::row(&what, Kind::Try, &[(say, say)], None))
            .collect();
        let mut sections = vec![menu::section(t!("tools_tab.its_skills"), skills)];
        sections.retain(|part| !part.rows.is_empty());
        Tab {
            inside: Some(TOOLS.to_string()),
            example: Some(words_for(tool, To::Off)),
            note: Some([t!("tools_tab.exactly"), "\n", &exactly].concat()),
            ..menu::tab(&page_of(tool), called(tool), sections)
        }
    };
    with_tools::names().map(page).collect()
}

/// Whether a page only lists what he can do. Nothing on it is a setting that
/// somebody looks for by its name.
pub(super) fn is_a_list(tab: &Tab) -> bool {
    let inside = tab.inside.as_deref();
    tab.name == SKILLS || inside == Some(SKILLS) || inside == Some(TOOLS)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Whether they switched this tool off.
    pub(super) fn is_switched_off(&self, tool: &str) -> bool {
        self.settings.paco.tools_off.iter().any(|off| off == tool)
    }

    /// Every tool of the AI in a row of its own, with a switch.
    pub(super) fn tools_tab(&self) -> Tab {
        let rows: Vec<Row> = with_tools::names()
            .map(|tool| {
                let off = words_for(tool, To::Off);
                let on = words_for(tool, To::On);
                let row = menu::switch(called(tool), &off, &on, !self.is_switched_off(tool));
                Row {
                    about: Some(lang::named("tool_about", tool).to_string()),
                    beside: Some(Choice {
                        label: t!("tools_tab.more").to_string(),
                        say: page_of(tool),
                    }),
                    ..row
                }
            })
            .collect();
        Tab {
            note: Some(t!("tools_tab.tools_note").to_string()),
            example: Some(t!("tools_tab.say_for_tools").to_string()),
            ..menu::tab(TOOLS, t!("tools_tab.tools"), vec![menu::section("", rows)])
        }
    }

    /// Switches a tool. Off comes with a question first, which says what they
    /// lose by it.
    pub(super) fn switch_a_tool(&mut self, session: &mut Session, wish: Wish) -> Reply {
        let Wish { tool, to } = wish;
        let name = called(tool);
        let is_off = self.is_switched_off(tool);
        match to {
            To::Off if !is_off => {
                let sure = words_for(tool, To::OffForSure);
                let asks = Reply {
                    careful: BASIC.contains(&tool),
                    ..Reply::ask_back(lang::named("tool_off", tool))
                }
                .choice(t!("tools_tab.turn_it_off"), sure.as_str())
                .choice(t!("tools_tab.keep_it"), words_for(tool, To::On));
                // "Yes" does it as well, and so do the words on the buttons.
                session.choices = asks.choices.clone();
                session.pending = Some(Pending::Offered(sure));
                return asks;
            }
            To::On if !is_off => return Reply::say(t!("tools_tab.kept", tool = name)),
            _ => {}
        }
        let mut settings = self.settings.clone();
        settings.paco.tools_off.retain(|off| off != tool);
        if to != To::On {
            settings.paco.tools_off.push(tool.to_string());
        }
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        match to {
            To::On => Reply::say(t!("tools_tab.is_on", tool = name)),
            _ => Reply::say(t!("tools_tab.is_off", tool = name))
                .choice(t!("tools_tab.turn_it_on"), words_for(tool, To::On)),
        }
    }

    /// What do_it hands back for an order that belongs to this folder: where it
    /// goes, or that they switched it off.
    pub(super) fn belongs_to(&self, folder: &str) -> blanks::Stop {
        match self.is_switched_off(folder) {
            true => blanks::Stop::Exact(t!("tools_tab.switched_off", folder = folder)),
            false => blanks::use_the_tool(folder),
        }
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Only with the word "tool" in it, and only for one that there is.
    #[test]
    fn a_tool_is_switched_in_a_few_ways() {
        for (text, tool, to) in [
            ("turn the music tool off", "music", To::Off),
            ("Turn off the music tool.", "music", To::Off),
            ("switch the tool do_it off for sure", DO_IT, To::OffForSure),
            ("turn the web look-ups tool back on", "look_it_up", To::On),
            ("turn on the tool weather", "weather", To::On),
        ] {
            assert_eq!(understand(text), Some(Wish { tool, to }), "{text}");
        }
        for text in [
            "turn the music off",
            "turn the lamp tool off",
            "what does the music tool do",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    /// Each skill names a tool that there is, and each tool has its name, its
    /// sentence and its warning.
    #[test]
    fn every_skill_has_a_tool_and_every_tool_its_words() {
        let tools: Vec<&str> = with_tools::names().collect();
        for tool in abilities::tools() {
            assert!(tools.contains(&tool), "{tool}");
        }
        for tool in tools {
            for part in ["tool_names", "tool_about", "tool_off"] {
                assert!(!lang::named(part, tool).is_empty(), "{part} {tool}");
            }
        }
    }
}

// END OF FILE
