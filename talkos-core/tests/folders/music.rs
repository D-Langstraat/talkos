// ============================================================================
// File: talkos-core/tests/folders/music.rs
// Module: Music (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A song out of blanks, and the player that is told to pause or go on. The
// files are empty and the player is a pretend one.
// ============================================================================

use super::*;
use crate::playing::{heard, started, with_media, ALBUM};

fn music(s: &mut Setup, say: &str, input: Value) -> (Reply, String) {
    with_tool(s, say, "music", input)
}

/// No name, "random" and "music" all start something at once, and the song
/// that is on is named.
#[test]
fn without_a_name_a_song_starts_at_once() {
    for what in [json!("random"), json!(""), json!("some music"), json!(null)] {
        let mut s = with_media(ALBUM);
        heard(&s, "Playing");
        s.write(".now-playing", "Playing\n");
        let input = json!({ "do": "play", "what": what });
        let (reply, got) = music(&mut s, "play something", input);
        assert!(got.contains("Playing Low Tide"), "{what}: {got}");
        assert!(got.contains("Fog by The Kites"), "{what}: {got}");
        assert!(!reply.asks && started(&s).len() == 1, "{what}: {reply:?}");
        assert_eq!(reply.changed, None, "nobody takes a song back");
    }
}

/// A name plays what is called that. Of something that isn't there, the AI
/// hears what there is.
#[test]
fn a_name_plays_what_is_called_that() {
    let mut s = with_media(ALBUM);
    s.write(".now-playing", "Playing\n");
    let input = json!({ "do": "play", "what": "paper boats" });
    let (_, got) = music(&mut s, "play paper boats", input);
    assert!(
        got.contains("Playing \"Paper Boats\" by The Tin Cups"),
        "{got}"
    );
    let input = json!({ "do": "play", "what": "Tuba Dreams" });
    let (_, got) = music(&mut s, "play tuba dreams", input);
    let says = "Nothing was done. \"Tuba Dreams\" isn't there. This is there: Low Tide (2 songs).";
    assert!(got.contains(says), "{got}");
    let (_, got) = music(
        &mut s,
        "what music do i have",
        json!({ "do": "show what they have" }),
    );
    assert!(got.contains("2 songs.\nLow Tide (2 songs)"), "{got}");
}

/// Done is only said when the player does it. One that goes on playing after a
/// pause is no pause.
#[test]
fn the_player_has_to_say_so_itself() {
    let mut s = with_media(ALBUM);
    heard(&s, "Playing");
    let (_, got) = music(&mut s, "that is loud, hold it", json!({ "do": "pause" }));
    assert!(got.contains("it can't be seen that it worked"), "{got}");
    heard(&s, "Paused");
    let (_, got) = music(&mut s, "so hold it now", json!({ "do": "pause" }));
    assert!(got.contains("Paused."), "{got}");
    // The same song is still on.
    heard(&s, "Playing");
    let (_, got) = music(&mut s, "skip this one", json!({ "do": "next" }));
    assert!(got.contains("it can't be seen that it worked"), "{got}");
    let (_, got) = music(&mut s, "sing it", json!({ "do": "sing" }));
    assert!(
        got.contains("Nothing was done. music can only do: play, pause, "),
        "{got}"
    );
}

/// do_it sends these on, and leaves alone what only sounds like music.
#[test]
fn do_it_points_to_music() {
    let mut s = with_media(ALBUM);
    for order in [
        "play paper boats",
        "next song",
        "close the player",
        "pause the music",
    ] {
        let (_, got) = with_tool(&mut s, "do the thing", "do_it", json!({ "order": order }));
        assert!(
            got.contains("Use the tool music for that."),
            "{order}: {got}"
        );
    }
    let order = "what's playing?";
    let (_, got) = with_tool(&mut s, "do the thing", "do_it", json!({ "order": order }));
    assert!(!got.contains("Use the tool music"), "{got}");
}

/// What worked once in their own words needs no AI the next time, also where a
/// folder did it. It is learned as the order for it, and not as "open".
#[test]
fn what_worked_once_needs_no_ai_the_next_time() {
    let mut s = with_media(ALBUM);
    heard(&s, "Paused");
    let (_, got) = music(&mut s, "hush the music box", json!({ "do": "pause" }));
    assert!(got.contains("Paused."), "{got}");
    s.by_tools("thanks", &["Sure.".into()]);
    let again = s.by_tools("hush the music box", &["Not this.".into()]);
    assert!(again.text.contains("Paused"), "{again:?}");
    let asked = s.model.asked.lock().unwrap().len();
    assert_eq!(asked, 0, "{again:?}");
}

// END OF FILE
