// ============================================================================
// File: talkos-core/tests/folders/names.rs
// Module: File Names (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A file or a folder is found under its real name when the AI writes it in
// another way: in the terminal, in the tools that open, read, change or look
// through one, and when a phrase is saved.
// ============================================================================

use super::*;

/// The copy is made, under the real name, in the folder with the space.
#[test]
fn a_file_with_a_space_is_found() {
    let mut s = setup(&[]);
    std::fs::create_dir_all(s.home.join("Desktop/north trip")).unwrap();
    s.write("Desktop/Red Kite.png", "feathers");
    s.write("Desktop/north trip/list.txt", "gloves");
    let command = "cp ~/Desktop/Red%20Kite.png ~/Desktop/north%20trip/Red%20Kite.png";
    let input = json!({ "command": command, "says": "Copies it." });
    let (_, got) = with_tool(&mut s, "copy it to my north trip folder", "terminal", input);
    assert!(!got.contains("There is no"), "{got}");
    let copy = s.home.join("Desktop/north trip/Red Kite.png");
    assert_eq!(std::fs::read_to_string(copy).unwrap(), "feathers");

    let input = json!({ "path": "~/Desktop/north%20trip/list.txt" });
    let (_, got) = with_tool(&mut s, "what is on that list", "read_file", input);
    assert!(got.contains("gloves"), "{got}");

    // One that isn't there either way is still no file.
    let input = json!({ "command": "cp ~/Desktop/Grey%20Kite.png ~/", "says": "Copies it." });
    let (_, got) = with_tool(&mut s, "copy the grey one too", "terminal", input);
    assert!(
        got.contains("There is no ~/Desktop/Grey%20Kite.png"),
        "{got}"
    );
}

/// A home with one folder whose name has an underscore, and one that only looks
/// like it.
fn with_a_trip() -> Setup {
    let s = setup(&[]);
    for folder in [
        "Desktop/north_trip",
        "Documents/north_trip_2",
        "Documents/old",
    ] {
        std::fs::create_dir_all(s.home.join(folder)).unwrap();
    }
    s.write("Desktop/north_trip/packing-list.txt", "gloves");
    s.write("Documents/old/Tent Plan.txt", "pegs");
    s
}

/// A phrase is saved with the place that is there, and does it in a new chat.
#[test]
fn a_phrase_gets_the_real_name() {
    let mut s = with_a_trip();
    for (when, then) in [
        ("6", "open my north trip folder"),
        ("7", "open ~/Trips/NorthTrip"),
    ] {
        let say = ["when i type ", when, ", open my north trip folder"].concat();
        let input = json!({ "do": "learn", "when": when, "then": then });
        let (_, got) = with_tool(&mut s, &say, "phrases", input);
        assert!(got.contains("open ~/Desktop/north_trip"), "{then}: {got}");
    }
    s.say("new chat");
    let reply = s.say("7");
    assert!(reply.ok && !reply.missed, "{}", reply.text);
    let opened = s.runner.pretended.lock().unwrap().join("\n");
    assert!(opened.contains("Desktop/north_trip"), "{opened}");

    // What is nowhere isn't saved.
    let say = "when i type 8, open my south trip folder";
    for then in ["open ~/Trips/SouthTrip", "open my south trip folder"] {
        let input = json!({ "do": "learn", "when": "8", "then": then });
        let (_, got) = with_tool(&mut s, say, "phrases", input);
        assert!(got.contains("There is no "), "{then}: {got}");
    }
    let (_, got) = with_tool(&mut s, "my phrases?", "phrases", json!({ "do": "show" }));
    assert!(got.contains("7") && !got.contains("8 "), "{got}");

    // And what names no file is nobody's business here.
    let input = json!({ "do": "learn", "when": "9", "then": "play some jazz" });
    let (_, got) = with_tool(&mut s, "when i type 9 play some jazz", "phrases", input);
    assert!(got.contains("play some jazz"), "{got}");
}

/// Each tool that needs a file finds it, and none takes one that looks alike.
#[test]
fn every_tool_looks_in_the_same_way() {
    let mut s = with_a_trip();
    let change = json!({ "path": "~/tent_plan.txt", "find": "pegs", "put": "ropes" });
    let say = "write ropes instead of pegs in my tent plan";
    let (reply, got) = with_tool(&mut s, say, "change_file", change);
    let plan = s.home.join("Documents/old/Tent Plan.txt");
    let now = std::fs::read_to_string(&plan).unwrap();
    assert_eq!(now, "ropes", "{} {got}", reply.text);

    let path = json!({ "path": "~/Trips/NorthTrip/Packing_List.txt" });
    let (_, got) = with_tool(&mut s, "what do i pack", "read_file", path);
    assert!(got.contains("gloves"), "{got}");

    let find = json!({ "words": ["gloves"], "folder": "~/Documents/North Trip" });
    let (_, got) = with_tool(&mut s, "where are my gloves", "search_files", find);
    assert!(got.contains("packing-list.txt"), "{got}");

    let open = json!({ "what": "~/North-Trip" });
    with_tool(&mut s, "open the trip folder", "open", open);
    let opened = s.runner.pretended.lock().unwrap().join("\n");
    assert!(opened.contains("Desktop/north_trip"), "{opened}");

    let copy = json!({ "command": "cp ~/Desktop/TentPlan.txt ~/Desktop/", "says": "Copies." });
    with_tool(&mut s, "copy it to the desktop", "terminal", copy);
    assert!(s.home.join("Desktop/Tent Plan.txt").is_file());

    // That folder isn't there, and neither is that file.
    let find = json!({ "words": ["gloves"], "folder": "~/Desktop/north_trips" });
    let (_, got) = with_tool(&mut s, "where are they now", "search_files", find);
    assert!(
        got.contains("There is no folder ~/Desktop/north_trips"),
        "{got}"
    );
    let path = json!({ "path": "~/Desktop/tent plans.txt" });
    let (_, got) = with_tool(&mut s, "and that one?", "read_file", path);
    assert!(!got.contains("ropes"), "{got}");
}

/// With two of them he asks, and a closed folder stays closed.
#[test]
fn several_are_a_question() {
    let mut s = with_a_trip();
    std::fs::create_dir_all(s.home.join("Documents/North Trip")).unwrap();
    let input = json!({ "do": "learn", "when": "7", "then": "open ~/NorthTrip" });
    let say = "when i type 7 open my north trip folder";
    let (_, got) = with_tool(&mut s, say, "phrases", input);
    assert!(
        got.contains("These fit: ~/Desktop/north_trip, ~/Documents/North Trip"),
        "{got}"
    );
    let input = json!({ "command": "ls ~/NorthTrip", "says": "Looks." });
    let (_, got) = with_tool(&mut s, "what's in it", "terminal", input);
    assert!(got.contains("These fit: "), "{got}");

    drop(s);
    let mut s = with_a_trip();
    std::fs::create_dir_all(s.home.join("Private")).unwrap();
    s.write("Private/Key_Code.txt", "4711");
    let input = json!({ "path": "~/keycode.txt" });
    let (_, got) = with_tool(&mut s, "what is the code", "read_file", input);
    assert!(!got.contains("4711") && !got.contains("Private"), "{got}");
}

/// A name for something new is never another one's, and what goes is shown first.
#[test]
fn new_names_stay_and_old_ones_are_shown() {
    let mut s = with_a_trip();
    let make = json!({ "command": "mkdir ~/NorthTrip", "says": "Makes it." });
    with_tool(&mut s, "make a folder called NorthTrip", "terminal", make);
    assert!(s.home.join("NorthTrip").is_dir());
    std::fs::remove_dir(s.home.join("NorthTrip")).unwrap();

    let copy = "cp ~/Desktop/north_trip/packing-list.txt ~/tentplan.txt";
    let input = json!({ "command": copy, "says": "Copies it." });
    with_tool(&mut s, "copy the list to tentplan.txt", "terminal", input);
    assert!(s.home.join("tentplan.txt").is_file());
    std::fs::remove_file(s.home.join("tentplan.txt")).unwrap();

    let goes = json!({ "command": "rm ~/Desktop/TentPlan.txt", "says": "Deletes it." });
    let (reply, _) = with_tool(&mut s, "delete my tentplan", "terminal", goes);
    assert!(reply.asks, "{}", reply.text);
    let shown = [reply.text, reply.details.unwrap_or_default()].concat();
    assert!(shown.contains("Documents/old/Tent Plan.txt"), "{shown}");
    assert!(s.home.join("Documents/old/Tent Plan.txt").is_file());
}

// END OF FILE
