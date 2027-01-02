// ============================================================================
// File: talkos-core/tests/folders/windows.rs
// Module: Windows (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Windows and desktops out of blanks. The desktop is a pretend one: every
// window is on the second of three.
// ============================================================================

use super::*;
use crate::spaces;

fn windows(s: &mut Setup, say: &str, input: Value) -> (Reply, String) {
    with_tool(s, say, "windows", input)
}

fn with_two_windows() -> Setup {
    let s = lived_in(&[]);
    *s.runner.windows.lock().unwrap() =
        "([(uint64 7, 'Firefox', 'News', ''), (uint64 8, 'Files', 'Home', '')],)".into();
    s
}

fn sent(s: &Setup, what: &str) -> bool {
    s.pretended().iter().any(|c| c.contains(what))
}

/// An open window goes to another desktop, with Undo in our line.
#[test]
fn a_window_goes_to_another_desktop_and_back() {
    let mut s = with_two_windows();
    let input = json!({ "do": "move to desktop", "what": "Firefox", "to": "desktop 1" });
    let (reply, got) = windows(&mut s, "firefox belongs on the first one", input);
    assert!(got.contains("Firefox is on desktop 1 now."), "{got}");
    let line = reply.changed.as_deref();
    assert_eq!(line, Some("Firefox is on desktop 1 now."));
    assert!(reply.choices.iter().any(|one| one.say == "undo that"));
    assert!(sent(&s, "Send \"$key\" 7 1"), "{:?}", s.pretended());
    let input = json!({ "do": "move to desktop", "what": "zebra", "to": 1 });
    let (_, got) = windows(&mut s, "zebra belongs there too", input);
    let says = "\"zebra\" isn't there. This is there: Firefox, Files.";
    assert!(got.contains(says), "{got}");
}

/// "It" is the window in front, and one that stays open isn't called closed.
#[test]
fn closing_it_means_the_one_in_front() {
    let mut s = with_two_windows();
    let input = json!({ "do": "close", "what": "it" });
    let (_, got) = windows(&mut s, "get that out of my way", input);
    assert!(sent(&s, "Act \"$key\" 7 close"), "{:?}", s.pretended());
    assert!(got.contains("still open"), "{got}");
    let (_, got) = windows(&mut s, "lock up now please", json!({ "do": "lock screen" }));
    assert!(got.contains("Done."), "{got}");
}

/// A desktop is made with a name, renamed by its number and gone to.
#[test]
fn desktops_are_made_and_named() {
    let mut s = lived_in(&[]);
    spaces::three(&s.home);
    let input = json!({ "do": "rename desktop", "what": "desktop 2", "to": "Garden" });
    let (reply, got) = windows(&mut s, "number two is for the garden", input);
    assert!(got.contains("Garden") && reply.changed.is_some(), "{got}");
    assert!(spaces::seen(&s.home).contains("2 Garden"), "{got}");
    let (_, got) = windows(&mut s, "what is where", json!({ "do": "show" }));
    assert!(got.contains("desktop 2 (Garden): Files"), "{got}");
    let input = json!({ "do": "go to", "what": "garden" });
    windows(&mut s, "bring me to the garden", input);
    assert!(
        spaces::seen(&s.home).contains("2* Garden"),
        "{:?}",
        s.pretended()
    );
}

/// A browser never goes on Paco's own desktop: it stays, and the AI gets the
/// sentence that says why. Another program goes there, and a browser goes to
/// the usual desktop.
#[test]
fn a_browser_stays_off_his_desktop() {
    let mut s = lived_in(&[]);
    *s.runner.windows.lock().unwrap() =
        "([(uint64 7, 'Firefox', 'News', ''), (uint64 8, 'Files', 'Home', '')],)".into();
    let start = json!({
        "here": 2,
        "own": true,
        "spaces": [
            {"number": 1, "name": "Web", "kept": true, "role": "web"},
            {"number": 2, "name": "TalkOS", "kept": true, "role": "paco"},
            {"number": 3, "name": "Desktop", "kept": true, "role": "work"},
        ],
        "windows": [
            {"id": 7, "app": "Firefox", "desktop": 1},
            {"id": 8, "app": "Files", "desktop": 3},
        ],
    });
    std::fs::write(s.home.join(spaces::FILE), start.to_string()).unwrap();
    let why = "Firefox has its own desktop and doesn't go on mine.";
    for to in ["desktop 2", "2", "TalkOS", "here", "next"] {
        let input = json!({ "do": "move to desktop", "what": "Firefox", "to": to });
        let (reply, _) = windows(&mut s, "firefox belongs over there", input);
        assert_eq!(reply.text, why, "{to}");
    }
    assert!(spaces::seen(&s.home).contains("1 Web:Firefox"));
    let input = json!({ "do": "open on desktop", "what": "Firefox", "to": "desktop 2" });
    let (reply, _) = windows(&mut s, "firefox should be over there", input);
    assert!(reply.text.ends_with(why), "{reply:?}");
    assert!(spaces::seen(&s.home).contains("1 Web:Firefox"));
    let input = json!({ "do": "move to desktop", "what": "Firefox", "to": "desktop 3" });
    windows(&mut s, "firefox belongs beside my files", input);
    let input = json!({ "do": "move to desktop", "what": "Files", "to": "desktop 2" });
    windows(&mut s, "and the files go to yours", input);
    let seen = spaces::seen(&s.home);
    assert!(
        seen.contains("3 Desktop:Firefox") && seen.contains("TalkOS:Files"),
        "{seen}"
    );
}

/// do_it sends these on, and keeps what has no blank.
#[test]
fn do_it_points_to_windows() {
    let mut s = with_two_windows();
    let mut to = |order: &str| {
        let input = json!({ "order": order });
        with_tool(&mut s, "do the thing", "do_it", input).1
    };
    for order in [
        "move firefox to desktop 1",
        "close firefox",
        "lock the screen",
    ] {
        let got = to(order);
        assert!(
            got.contains("Use the tool windows for that."),
            "{order}: {got}"
        );
    }
    assert!(!to("minimize firefox").contains("Use the tool"));
}

// END OF FILE
