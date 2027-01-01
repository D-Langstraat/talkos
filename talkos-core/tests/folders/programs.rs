// ============================================================================
// File: talkos-core/tests/folders/programs.rs
// Module: Programs and weather (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Installing, removing and updating out of blanks: each is put to them first,
// and nothing runs before the yes. And what the weather folder does with a day.
// ============================================================================

use super::*;

/// The command is shown with a question, and a no leaves everything as it is.
#[test]
fn a_program_goes_only_after_a_yes() {
    let mut s = setup(&[]);
    let input = json!({ "do": "install", "what": "VLC" });
    let (reply, _) = with_tool(&mut s, "i would like to have vlc", "programs", input);
    assert!(reply.asks, "{reply:?}");
    let shown = reply.details.clone().unwrap_or_default();
    assert!(shown.contains("apt-get install -y vlc"), "{reply:?}");
    s.say("no");
    let ran = s.pretended();
    assert!(
        !ran.iter().any(|c| c.contains("apt-get install")),
        "{ran:?}"
    );

    let input = json!({ "do": "remove", "what": "zebra paint" });
    let (_, got) = with_tool(&mut s, "zebra paint can go", "programs", input);
    assert!(got.contains("\"zebra paint\" isn't there."), "{got}");
}

/// An update is for Paco or for everything, and no other word does one.
#[test]
fn an_update_is_for_paco_or_for_everything() {
    let mut s = setup(&[]);
    let input = json!({ "do": "update", "what": "firefox" });
    let (_, got) = with_tool(&mut s, "firefox feels old", "programs", input);
    assert!(
        got.contains("update can only do: Paco, everything."),
        "{got}"
    );
    let input = json!({ "do": "update", "what": "Paco" });
    let (_, got) = with_tool(&mut s, "get your own newest one", "programs", input);
    assert!(got.contains("no version of me"), "there is no file: {got}");
    let order = "install vlc";
    let input = json!({ "order": order });
    let (_, got) = with_tool(&mut s, "do the thing", "do_it", input);
    assert!(got.contains("Use the tool programs for that."), "{got}");
}

/// What isn't a day looks nothing up.
#[test]
fn a_day_has_to_be_one() {
    let mut s = setup(&[]);
    let input = json!({ "place": "Oslo", "day": "when the cows come home" });
    let (_, got) = with_tool(&mut s, "how will it be then", "weather", input);
    assert!(
        got.contains("Nothing was looked up. \"when the cows come home\" isn't clear as a day."),
        "{got}"
    );
    let input = json!({ "order": "what's the weather in Oslo tomorrow" });
    let (_, got) = with_tool(&mut s, "do the thing", "do_it", input);
    assert!(got.contains("Use the tool weather for that."), "{got}");
}

// END OF FILE
