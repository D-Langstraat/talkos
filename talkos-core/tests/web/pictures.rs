//! Getting a picture, from a pretend site with free ones.

use super::*;

/// Two pictures of a barn, a small one, and something that isn't a picture.
fn site() -> FakeServer {
    FakeServer::with(|_, asked| {
        let address = asked.site();
        let line = asked.line.to_lowercase();
        if line.contains("/files/") {
            return match line.contains("fake") {
                true => (200, b"<html>pay here</html>".to_vec()),
                false => (200, b"\x89PNG and the rest".to_vec()),
            };
        }
        if !line.contains("barn") {
            return (200, b"{}".to_vec());
        }
        let one = |at: u32, title: &str, file: &str, wide: u32| {
            format!(
                r#""{at}":{{"title":"File:{title}.png","index":{at},"imageinfo":[{{"url":"{address}/files/{file}",
                "descriptionurl":"{address}/wiki/{at}","mime":"image/png","width":{wide},"height":900,
                "extmetadata":{{"Artist":{{"value":"<a href=\"x\">Ada Low</a>"}},"LicenseShortName":{{"value":"CC BY 4.0"}}}}}}]}}"#
            )
        };
        let pages = [
            one(1, "Cow beside a house", "cow", 2000),
            one(2, "Red barn (fake)", "fake", 2000),
            one(3, "Red_barn in snow", "snow", 2000),
            one(4, "Red barn, tiny", "tiny", 100),
            one(5, "Old red barn", "old", 1500),
        ];
        (
            200,
            format!(r#"{{"query":{{"pages":{{{}}}}}}}"#, pages.join(",")).into_bytes(),
        )
    })
}

fn with_pictures() -> (Setup, FakeServer) {
    let server = site();
    let mut s = setup(&[]);
    s.assistant.gets_pictures_from(&server.url());
    std::fs::create_dir_all(s.home.join("Pictures")).unwrap();
    std::fs::create_dir_all(s.home.join("Desktop")).unwrap();
    (s, server)
}

#[test]
fn a_free_picture_comes_after_one_yes_and_says_where_from() {
    let (mut s, server) = with_pictures();
    let reply = s.say("get me a picture of a red barn");
    assert!(
        reply.text.contains("with only these words: red barn."),
        "{reply:?}"
    );
    assert!(server.requests().is_empty(), "nothing goes out unasked");
    let reply = s.say("1");
    let file = s.home.join("Pictures/red barn.png");
    assert!(file.is_file(), "{reply:?}");
    assert!(
        reply
            .text
            .contains("Wikimedia Commons (Ada Low, CC BY 4.0)"),
        "{reply:?}"
    );
    // The page that said it was a picture isn't kept, and the one with both
    // words in its name comes first.
    let about = reply.details.clone().unwrap();
    assert!(about.contains("Red barn in snow"), "{about}");
    // Another one lands beside it.
    let reply = s.say("another one");
    assert!(reply.text.contains("red barn (2).png"), "{reply:?}");
    assert!(reply.details.unwrap().contains("Old red barn"));
}

#[test]
fn it_goes_where_they_say() {
    let (mut s, server) = with_pictures();
    s.say("always look things up without asking me");
    let reply = s.say("can you download a png of a red barn and place it on the desktop");
    assert!(reply.ok, "{reply:?}");
    assert!(s.home.join("Desktop/red barn.png").is_file());
    let reply = s.say("find me a photo of a purple submarine");
    assert!(reply.text.contains("has no picture of that"), "{reply:?}");
    // One of their own is meant when there is one.
    std::fs::write(s.home.join("Pictures/anna wedding.jpg"), "x").unwrap();
    let before = server.requests().len();
    s.say("show me a photo of anna wedding");
    assert_eq!(server.requests().len(), before);
}

/// What the real site says when it has too much to do, with a status that says
/// that all is well.
const BUSY: &str = r#"{"error":{"code":"cirrussearch-too-busy-error","info":"Search is currently too busy. Please try again later.","*":"See the API for usage."},"servedby":"mw"}"#;

#[test]
fn a_busy_site_is_asked_again_and_never_has_nothing() {
    let server = FakeServer::with(|_, _| (200, BUSY.as_bytes().to_vec()));
    let mut s = setup(&[]);
    s.assistant.gets_pictures_from(&server.url());
    s.say("always look things up without asking me");
    let reply = s.say("get me a picture of a red barn");
    assert_eq!(server.requests().len(), 3);
    assert!(reply.text.contains("too busy right now"), "{reply:?}");
    let offers: Vec<&str> = reply.choices.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(offers, ["Try again", "Search the web"]);
}

#[test]
fn a_site_that_was_busy_for_a_moment_still_brings_it() {
    let good = site();
    let address = good.url();
    let server = FakeServer::with(move |n, _| match n {
        0 | 1 => (200, BUSY.as_bytes().to_vec()),
        _ => {
            let one = format!(
                r#"{{"query":{{"pages":{{"3":{{"title":"File:Red barn.png","index":3,"imageinfo":[{{"url":"{address}/files/snow","mime":"image/png","width":2000,"height":900}}]}}}}}}}}"#
            );
            (200, one.into_bytes())
        }
    });
    let mut s = setup(&[]);
    s.assistant.gets_pictures_from(&server.url());
    std::fs::create_dir_all(s.home.join("Pictures")).unwrap();
    s.say("always look things up without asking me");
    let reply = s.say("get me a picture of a red barn");
    assert!(s.home.join("Pictures/red barn.png").is_file(), "{reply:?}");
}

#[test]
fn a_busy_encyclopedia_says_so_too() {
    let server = FakeServer::with(|_, _| (200, BUSY.as_bytes().to_vec()));
    let mut s = setup(&["I don't know.", "I don't know.", "I don't know."]);
    s.assistant.reads_from(&server.url());
    s.say("always look things up without asking me");
    let reply = s.say("look up \"Pale Kites\"");
    assert!(reply.text.contains("too busy right now"), "{reply:?}");
}
