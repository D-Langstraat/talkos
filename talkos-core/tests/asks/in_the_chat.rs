// ============================================================================
// File: talkos-core/tests/asks/in_the_chat.rs
// Module: Pictures in the Chat (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Pictures that stand beside the words, and stay in the chat with them: for
// how long, for whom, and what else goes along.
// ============================================================================

use super::*;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::Ordering::Relaxed;

/// A small red picture, as the text that the bytes of its file become.
const RED: &str = "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAFElEQVR4nGPcIifHgA0wYRUdtBIAwT4BAJ5wvwYAAAAASUVORK5CYII=";

/// Puts that picture into the Pictures folder under this name, and returns its
/// path.
fn picture(s: &Setup, name: &str) -> String {
    let place = s.home.join("Pictures").join(name);
    std::fs::create_dir_all(place.parent().unwrap()).unwrap();
    std::fs::write(&place, BASE64.decode(RED).unwrap()).unwrap();
    place.to_string_lossy().into_owned()
}

/// Says something with these pictures beside it. `answer` is what the model
/// says to that.
fn say_with(s: &mut Setup, pictures: &[String], text: &str, answer: &str) -> Reply {
    s.model.answers.lock().unwrap().push(answer.to_string());
    s.assistant
        .handle_with(&mut s.session, pictures, text, &mut |_| {})
}

/// Returns the files of all pictures that the chats keep a copy of.
fn kept() -> Vec<PathBuf> {
    let data = PathBuf::from(std::env::var("TALKOS_DATA_DIR").unwrap());
    let all = std::fs::read_dir(data.join("pictures"));
    all.map_or(Vec::new(), |all| all.flatten().map(|e| e.path()).collect())
}

/// Whether a picture was in the last request to the model, anywhere in the
/// chat that it reads.
fn sent_a_picture(s: &Setup) -> bool {
    s.last_question().contains("[with a picture]")
}

/// The next questions still have the picture. Its copy is only for the user,
/// outlives the file it was made from and a restart, and goes when the chat is
/// deleted.
#[test]
fn a_picture_stays_with_what_was_said_and_goes_with_its_chat() {
    let mut s = setup(&[]);
    s.model.sees.store(true, Relaxed);
    s.has_tools();
    let barn = picture(&s, "red barn.png");
    let reply = say_with(&mut s, &[barn], "what is this?", "A red barn.");
    assert_eq!(reply.text, "A red barn.", "{reply:?}");
    // Three in a row, and none of them is about the file.
    for (said, answer) in [
        (
            "where could that be?",
            "Looks like Vermont, because of the hills.",
        ),
        ("when was it made", "Around 1900, going by the roof."),
        ("and who lives there", "Nobody that I can see."),
    ] {
        let reply = s.by_tools(said, &[answer.into()]);
        assert_eq!(reply.text, answer, "{said}: {reply:?}");
        assert!(sent_a_picture(&s), "{said}");
    }

    let kept_now = kept();
    let [copy] = &kept_now[..] else {
        panic!("{kept_now:?}");
    };
    let mode = std::fs::metadata(copy).unwrap().permissions().mode();
    // 0o600 means that only the user can read and write it.
    assert_eq!(mode & 0o777, 0o600);
    // It's there without the one it was made from, and after a restart.
    std::fs::remove_dir_all(s.home.join("Pictures")).unwrap();
    s.restart();
    let so_far = s.assistant.so_far(10);
    assert_eq!(so_far[0].asked, "what is this?");
    assert_eq!(so_far[0].brought.len(), 1, "{so_far:?}");
    assert_eq!(so_far[0].brought[0].path, copy.to_string_lossy());
    assert!(so_far[1].brought.is_empty());
    let reply = s.by_tools("what color is the picture", &["Red.".into()]);
    assert_eq!(reply.text, "Red.", "{reply:?}");
    assert!(sent_a_picture(&s));

    let asks = s.order("delete this chat");
    assert!(asks.asks && asks.text.contains("chat"), "{asks:?}");
    let reply = s.say("yes");
    assert!(reply.ok, "{reply:?}");
    // For some seconds it could come back.
    s.assistant.finish_leaving(true);
    assert!(kept().is_empty(), "{:?}", kept());
    // And it isn't in front of anybody any more.
    s.by_tools("what color was it", &["What was?".into()]);
    assert!(!sent_a_picture(&s));
}

/// In a private chat the picture is looked at, and no copy is made.
#[test]
fn a_private_chat_keeps_no_picture() {
    let mut s = setup(&[]);
    s.model.sees.store(true, Relaxed);
    let barn = picture(&s, "red barn.png");
    s.say("private chat");
    let reply = say_with(&mut s, &[barn], "what is this?", "A red barn.");
    assert_eq!(reply.text, "A red barn.", "{reply:?}");
    assert!(kept().is_empty());
}

/// The model gets both at once, and to do something with one it gets the place
/// of the file.
#[test]
fn several_are_looked_at_together() {
    let mut s = setup(&[]);
    s.model.sees.store(true, Relaxed);
    let two = [picture(&s, "barn.png"), picture(&s, "mill.png")];
    let reply = say_with(&mut s, &two, "which one is older?", "The mill.");
    assert_eq!(reply.text, "The mill.", "{reply:?}");
    let asked = s.model.asked.lock().unwrap().last().cloned().unwrap();
    assert_eq!(asked.matches("[with a picture]").count(), 2);
    assert_eq!(s.assistant.so_far(1)[0].brought.len(), 2);
    // Whoever is told to do something with one knows where it lies.
    s.has_tools();
    let wish = serde_json::json!({ "order": "make it my wallpaper" });
    *s.model.answers.lock().unwrap() = vec![
        crate::asks::at_the_tools::call("do_it", wish),
        "It's up there.".into(),
    ];
    let say = "put this up behind everything";
    s.assistant
        .handle_with(&mut s.session, &two[..1], say, &mut |_| {});
    let asked = s.last_question();
    assert!(asked.contains("Pictures/barn.png"), "{asked}");
    // There is no desktop here to take it, and it is told so.
    assert!(asked.contains("didn't take that picture"), "{asked}");
}

/// A copy of the chats that somebody makes for themselves has the pictures in
/// it.
#[test]
fn the_box_with_the_chats_takes_the_pictures_along() {
    use talkos_core::core::boxes::{self, Kind};
    let mut s = setup(&[]);
    s.model.sees.store(true, Relaxed);
    let barn = picture(&s, "red barn.png");
    say_with(&mut s, &[barn], "what is this?", "A red barn.");
    let out = s.home.join("copy");
    boxes::copy_out(&[Kind::Chats], &out).unwrap();
    let inside = std::fs::read_dir(&out).unwrap().flatten().next().unwrap();
    let pictures = std::fs::read_dir(inside.path().join("pictures")).unwrap();
    assert_eq!(pictures.count(), 1);
    let named = boxes::inside(Kind::Chats).unwrap().files;
    assert!(named.iter().any(|path| path.ends_with("pictures")));
}

/// A question that stands on its own brings no picture along again, and
/// nothing under its answer says that one was looked at.
#[test]
fn a_new_question_leaves_the_picture_behind() {
    let mut s = setup(&[]);
    s.model.sees.store(true, Relaxed);
    s.has_tools();
    let barn = picture(&s, "red barn.png");
    say_with(&mut s, &[barn], "what is this?", "A red barn.");
    let hills = "In the hills, by the look of it.";
    let reply = s.by_tools("where could that be", &[hills.into()]);
    assert!(sent_a_picture(&s), "{reply:?}");
    let page = "A bakery counts what comes back.\nStale 41\nBurnt 12\nWrong order 7\nWhich \
                chart shows the biggest cause first?\nA. Pie\nB. Pareto";
    for asks in [
        "what is a pareto chart",
        "which weighs more, a barn owl or a crow, and what do they eat in winter",
        page,
    ] {
        let reply = s.by_tools(asks, &["Something else.".into()]);
        assert_eq!(reply.text, "Something else.", "{asks}");
        // The one in the chat stays there once, and none comes with this.
        let asked = s.last_question();
        assert!(asked.matches("[with a picture]").count() <= 1, "{asks}");
        assert!(reply.evidence.is_empty(), "{asks}: {reply:?}");
        assert!(
            reply.credit.is_none_or(|credit| !credit.contains("barn")),
            "{asks}"
        );
    }
}

// END OF FILE
