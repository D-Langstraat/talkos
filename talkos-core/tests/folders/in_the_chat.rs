// ============================================================================
// File: talkos-core/tests/folders/in_the_chat.rs
// Module: In the Chat (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What the AI gets to read beside the next line: that our code did something,
// where a picture from before lies, and which page "it" may mean.
//
//   - Each of these once stood there too long or not at all, and then "close
//     it" closed nothing.
// ============================================================================

use super::*;

/// Where the picture note begins that says what "it" means.
const IT_IS_THE_PICTURE: &str = "They put a picture into the chat, and you see it.";

/// They say a line and the AI answers with these words. Returns all that it got.
fn read_for(s: &mut Setup, say: &str) -> String {
    s.by_tools(say, &["Mhm.".into()]);
    s.model.asked.lock().unwrap().last().cloned().unwrap()
}

/// A red picture of 8 by 8 dots, where they would have put it themselves.
fn a_picture(s: &Setup) -> String {
    use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
    const RED: &str = "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAFElEQVR4nGPcIifHgA0wYRUdtBIAwT4BAJ5wvwYAAAAASUVORK5CYII=";
    let place = s.home.join("red barn.png");
    std::fs::write(&place, BASE64.decode(RED).unwrap()).unwrap();
    place.to_string_lossy().into_owned()
}

/// "It" means the picture only in the line right after it. Later there is one
/// plain sentence with its place.
#[test]
fn a_picture_is_it_for_one_line() {
    let mut s = setup(&[]);
    let sees = &s.model.sees;
    sees.store(true, std::sync::atomic::Ordering::Relaxed);
    let file = a_picture(&s);
    s.assistant.is_here(&mut s.session, &[file]);
    let got = read_for(&mut s, "put a copy of it on my desktop");
    assert_eq!(got.matches(IT_IS_THE_PICTURE).count(), 1, "{got}");
    for say in ["how far away is the moon", "and how old is it"] {
        let got = read_for(&mut s, say);
        let (_, extra) = got.rsplit_once("[They write]").map_or(("", ""), |_| {
            got.rsplit_once("[Only for you, they didn't write this]")
                .unwrap_or_default()
        });
        let extra = if extra.is_empty() { &got } else { extra };
        assert!(
            extra.contains("The picture they put in earlier lies at ~/red barn.png.\n"),
            "{extra}"
        );
    }
}

/// The same when the line after the picture was done by our code.
#[test]
fn a_line_of_our_code_counts_too() {
    let mut s = setup(&[]);
    let sees = &s.model.sees;
    sees.store(true, std::sync::atomic::Ordering::Relaxed);
    let file = a_picture(&s);
    s.assistant.is_here(&mut s.session, &[file]);
    s.order("set the volume to 40%");
    let got = read_for(&mut s, "close it");
    assert!(!got.contains(IT_IS_THE_PICTURE), "{got}");
    assert!(
        got.contains("The picture they put in earlier lies at"),
        "{got}"
    );
    // And what our code did stands in the chat as something that was done.
    let done = "Done. This is what happened: ";
    assert!(got.contains(done) && got.contains("40%"), "{got}");
}

/// "Closed." alone is a report after an order, and our line stands under it.
/// After a question it is the answer.
#[test]
fn one_word_can_say_too_much() {
    let mut s = setup(&[]);
    let reply = s.by_tools("close that thing over there", &["Closed.".into()]);
    assert_eq!(
        reply.text,
        "Closed.\n\nThat isn't done yet. Nothing has changed."
    );
    let reply = s.by_tools("is a museum open or closed on mondays", &["Closed.".into()]);
    assert_eq!(reply.text, "Closed.");
}

// END OF FILE
