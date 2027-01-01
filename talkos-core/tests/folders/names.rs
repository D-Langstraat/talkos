// ============================================================================
// File: talkos-core/tests/folders/names.rs
// Module: File Names (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A file that has a space in its name is found when the AI writes "%20" there,
// in the terminal and in the tools that read or open one.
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

// END OF FILE
