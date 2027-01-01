// ============================================================================
// File: talkos-core/tests/folders/tools.rs
// Module: Skills and Tools (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The two tabs of the settings with what Paco can do and what the AI gets, and
// what happens with a tool that is switched off.
// ============================================================================

use super::*;
use talkos_core::core::assistant::menu::{Row, Tab};

fn page(s: &Setup, name: &str) -> Tab {
    let tabs = s.assistant.menu().tabs;
    tabs.into_iter().find(|tab| tab.name == name).unwrap()
}

fn rows(s: &Setup, name: &str) -> Vec<Row> {
    let sections = page(s, name).sections;
    sections.into_iter().flat_map(|part| part.rows).collect()
}

/// Every skill stands on one of the pages, and every tool has a row. All of
/// them are on.
#[test]
fn both_tabs_show_all_there_is() {
    let s = setup(&[]);
    let groups = rows(&s, "skills");
    assert_eq!(groups.len(), 8);
    let of = |group: &Row| rows(&s, &group.choices[0].say).len();
    assert_eq!(groups.iter().map(of).sum::<usize>(), 169);
    let tools = rows(&s, "tools");
    assert_eq!(tools.len(), 31);
    assert!(tools.iter().all(|row| row.now == Some(1)));
    let music = tools.iter().find(|row| row.label == "Music").unwrap();
    let more = page(&s, &music.beside.as_ref().unwrap().say);
    let note = more.note.unwrap_or_default();
    assert!(note.contains("Plays, pauses and skips songs, films and shows they have."));
    let skills = &more.sections[0].rows;
    assert!(skills
        .iter()
        .any(|row| row.choices[0].say == "play a random song"));
}

fn music(s: &Setup) -> Option<usize> {
    let all = rows(s, "tools");
    all.into_iter().find(|row| row.label == "Music")?.now
}

/// Off after a question, gone from what the AI gets, and do_it doesn't do it in
/// its place. On again asks nothing.
#[test]
fn a_tool_that_is_off_is_gone() {
    let mut s = setup(&[]);
    let asks = s.order("turn the music tool off");
    assert_eq!(asks.text, "Paco can't play music while this is off.");
    assert!(asks.asks, "{asks:?}");
    let labels: Vec<&str> = asks.choices.iter().map(|one| one.label.as_str()).collect();
    assert_eq!(labels, ["Turn it off", "Keep it"]);
    s.say("Keep it");
    assert_eq!(music(&s), Some(1));
    s.order("turn the music tool off");
    let off = s.say("Turn it off");
    assert!(off.text.starts_with("Music is off."), "{off:?}");
    assert_eq!(music(&s), Some(0));
    // It stands in the file, so it stays off after a restart.
    let file = std::fs::read_to_string(s.home.join("../config/config.toml")).unwrap();
    assert!(file.contains("tools_off = [\"music\"]"), "{file}");
    let (_, got) = with_tool(
        &mut s,
        "some tunes please",
        "music",
        json!({ "do": "play" }),
    );
    assert!(got.contains("there is no tool \"music\""), "{got}");
    let order = json!({ "order": "play a random song" });
    let (_, got) = with_tool(&mut s, "then some other way", "do_it", order);
    assert!(
        got.contains("Nothing was done. They switched the tool music off."),
        "{got}"
    );
    // No AI turns it on again by itself.
    let order = json!({ "order": "turn the music tool on" });
    let (reply, _) = with_tool(&mut s, "do me a favor", "do_it", order);
    assert!(reply.asks || music(&s) == Some(0), "{reply:?}");
    s.say("no");
    assert_eq!(music(&s), Some(0));
    assert_eq!(s.order("turn the music tool on").text, "Music is on.");
    assert_eq!(music(&s), Some(1));
}

/// The list says for each skill where it is. do_it sends each one there, and
/// keeps only what is its own.
#[test]
fn each_skill_is_where_the_list_says() {
    let mut s = setup(&[]);
    let folders = [
        "Plans",
        "Music",
        "Lists",
        "Windows",
        "Programs",
        "Weather",
        "Chats",
        "Phrases",
        "Paco himself",
        "Undo",
        "Backups",
    ];
    let tools = rows(&s, "tools");
    for row in tools
        .iter()
        .filter(|row| folders.contains(&row.label.as_str()))
    {
        let on = &row.choices[1].say;
        let folder = on.split(' ').nth(3).unwrap();
        let skills = rows(&s, &row.beside.as_ref().unwrap().say);
        for order in skills.iter().map(|row| &row.choices[0].say) {
            let input = json!({ "order": order });
            let (_, got) = with_tool(&mut s, "just do that", "do_it", input);
            let says = ["Use the tool ", folder, " for that."].concat();
            assert!(got.contains(&says), "{folder}: {order}: {got}");
        }
    }
}

// END OF FILE
