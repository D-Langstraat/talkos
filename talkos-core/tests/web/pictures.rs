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
    let reply = s.order("get me a picture of a red barn");
    assert!(
        reply.text.contains("with only these words: red barn."),
        "{reply:?}"
    );
    assert!(server.requests().is_empty(), "nothing goes out unasked");
    let reply = s.say("1");
    // It is only seen. Nothing lies anywhere in their folders.
    assert!(reply.text.contains("isn't saved"), "{reply:?}");
    let in_theirs = |s: &Setup| -> Vec<String> {
        ["Desktop", "Pictures", "Downloads", "Documents"]
            .iter()
            .flat_map(|name| std::fs::read_dir(s.home.join(name)).unwrap().flatten())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(in_theirs(&s), Vec::<String>::new());
    let labels: Vec<&str> = reply.choices.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Open it", "Save as…", "Save to Desktop"]);
    let file = PathBuf::from(&reply.pictures[0].path);
    assert!(file.is_file() && file.ends_with("red barn.png"));
    let whose = reply.credit.as_deref().unwrap_or_default();
    assert_eq!(whose, "Wikimedia Commons · Ada Low, CC BY 4.0");
    // It is seen in the answer, and opens when someone wants it bigger.
    assert_eq!(reply.pictures.len(), 1);
    assert!(!reply.step_aside);
    let save = reply.choices[2].say.clone();
    // The page that said it was a picture isn't kept, and the one with both
    // words in its name comes first.
    let about = reply.all_details.clone().unwrap();
    assert!(about.contains("Red barn in snow"), "{about}");
    // One press keeps it.
    assert!(s.order(&save).ok);
    assert_eq!(in_theirs(&s), ["red barn.png"]);
    // Something else in between, and it still knows which picture.
    s.order("volume up");
    let reply = s.order("another picture");
    assert!(
        reply.all_details.clone().unwrap().contains("Old red barn"),
        "{reply:?}"
    );
    assert_eq!(in_theirs(&s), ["red barn.png"]);
}

#[test]
fn a_shown_picture_becomes_the_background_by_asking() {
    for said in [
        "make it my background",
        "make the red barn jpg my background",
        "set my wallpaper to the red barn picture",
    ] {
        let (mut s, _server) = with_pictures();
        for name in ["picture-uri", "picture-uri-dark", "picture-options"] {
            let key = format!("org.gnome.desktop.background {name}");
            let old = "'old'".to_string();
            s.runner.settings.lock().unwrap().insert(key, old);
        }
        s.order("always look things up without asking me");
        s.order("find a picture of a red barn");
        s.order("volume up");
        let reply = s.order(said);
        assert!(reply.ok && !reply.missed, "{said}: {reply:?}");
        let kept = s.home.join(".local/share/backgrounds/red barn.png");
        assert!(kept.is_file(), "{said}: {reply:?}");
        assert!(reply.text.contains("red barn.png"), "{said}: {reply:?}");
        let back = s.say("undo");
        assert!(back.ok, "{said}: {back:?}");
        assert!(
            s.pretended().join("\n").contains("gio trash") || !kept.exists(),
            "{said}: {back:?} {:?}",
            s.pretended().last()
        );
    }
    let (mut s, _server) = with_pictures();
    let reply = s.order("make the blue barn picture my background");
    assert!(
        reply.text.contains("no picture called blue barn"),
        "{reply:?}"
    );
    assert!(reply.choices[0].say.contains("as my background"));
}

#[test]
fn several_are_saved_with_one_press() {
    let (mut s, _server) = with_pictures();
    s.order("always look things up without asking me");
    let reply = s.order("show me two pictures of a red barn");
    assert_eq!(reply.pictures.len(), 2, "{reply:?}");
    assert_eq!(reply.choices[0].label, "Save all to Desktop");
    assert_eq!(
        std::fs::read_dir(s.home.join("Desktop")).unwrap().count(),
        0
    );
    let press = reply.choices[0].say.clone();
    assert!(s.say(&press).ok);
    assert_eq!(
        std::fs::read_dir(s.home.join("Desktop")).unwrap().count(),
        2
    );
}

#[test]
fn it_goes_where_they_say() {
    let (mut s, server) = with_pictures();
    s.order("always look things up without asking me");
    let reply = s.order("can you download a png of a red barn and place it on the desktop");
    assert!(reply.ok, "{reply:?}");
    assert!(s.home.join("Desktop/red barn.png").is_file());
    let reply = s.order("find me a photo of a purple submarine");
    assert!(
        reply.text.contains("I found no free picture of that"),
        "{reply:?}"
    );
    // One of their own is meant when there is one.
    std::fs::write(s.home.join("Pictures/anna wedding.jpg"), "x").unwrap();
    let before = server.requests().len();
    s.order("show me a photo of anna wedding");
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
    s.order("always look things up without asking me");
    let reply = s.order("get me a picture of a red barn");
    assert_eq!(server.requests().len(), 3);
    assert!(reply.text.contains("too busy right now"), "{reply:?}");
    let offers: Vec<&str> = reply.choices.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(offers, ["Try again", "Open a web search"]);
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
    std::fs::create_dir_all(s.home.join("Desktop")).unwrap();
    s.order("always look things up without asking me");
    let reply = s.order("get me a picture of a red barn");
    assert_eq!(reply.pictures.len(), 1, "{reply:?}");
}

#[test]
fn a_busy_encyclopedia_says_so_too() {
    let server = FakeServer::with(|_, _| (200, BUSY.as_bytes().to_vec()));
    let mut s = setup(&["I don't know.", "I don't know.", "I don't know."]);
    s.assistant.reads_from(&server.url());
    s.order("always look things up without asking me");
    let reply = s.order("look up \"Pale Kites\"");
    assert!(reply.text.contains("too busy right now"), "{reply:?}");
}

/// "1" is the button right there, whatever was moved or turned up before.
#[test]
fn a_number_is_the_button_in_sight() {
    for before in ["put your window on the left half", "volume up"] {
        let (mut s, _server) = with_pictures();
        s.order(before);
        s.order("get me a picture of a red barn");
        assert_eq!(s.say("1").pictures.len(), 1, "{before}");
    }
}

/// How the other site answers. The address of the site where it found the
/// picture is in there too, and nothing is ever asked for there.
fn second_site() -> FakeServer {
    FakeServer::with(|_, asked| {
        let address = asked.site();
        if asked.line.contains("/thumb/") {
            return (200, b"\xff\xd8\xff and the rest".to_vec());
        }
        let one = |title: &str, thumb: &str, license: &str, wide: u32| {
            format!(
                r#"{{"title":"{title}","thumbnail":"{thumb}","url":"https://elsewhere.example/a.jpg",
                "foreign_landing_url":"https://elsewhere.example/a","creator":"Bo Hill",
                "license":"{license}","license_version":"2.0","width":{wide},"height":800}}"#
            )
        };
        let thumb = format!("{address}/v1/images/1/thumb/");
        let hits = [
            one("Red barn, tiny", &thumb, "by", 90),
            one(
                "Red barn far away",
                "https://elsewhere.example/b.jpg",
                "by",
                2000,
            ),
            one("Red barn at dawn", &thumb, "by-sa", 2000),
        ];
        let all = format!(r#"{{"result_count":3,"results":[{}]}}"#, hits.join(","));
        (200, all.into_bytes())
    })
}

#[test]
fn a_second_site_helps_out() {
    let nothing = FakeServer::with(|_, _| (200, b"{}".to_vec()));
    let second = second_site();
    let mut s = setup(&[]);
    s.assistant.gets_pictures_from(&nothing.url());
    s.assistant.then_gets_pictures_from(&second.url());
    std::fs::create_dir_all(s.home.join("Desktop")).unwrap();
    let asks = s.order("get me a picture of a red barn");
    // One yes is for both, so both are named.
    assert!(asks.text.contains("Openverse"), "{asks:?}");
    assert!(second.requests().is_empty());
    let reply = s.say("1");
    assert!(
        reply.pictures[0].path.ends_with("red barn.jpg"),
        "{reply:?}"
    );
    let whose = reply.credit.as_deref().unwrap_or_default();
    assert_eq!(whose, "Openverse · Bo Hill, CC BY-SA 2.0");
    assert_eq!(reply.pictures[0].what, "Red barn at dawn");
}

#[test]
fn pictures_open_right_away_for_who_wants_that() {
    let (mut s, _server) = with_pictures();
    s.order("always look things up without asking me");
    s.order("always open the pictures you get");
    let reply = s.order("get me a picture of a red barn");
    assert!(reply.step_aside, "{reply:?}");
    s.order("don't open pictures right away");
    let reply = s.order("get me a picture of a red barn");
    assert!(!reply.step_aside, "{reply:?}");
}

/// What was shown in a private chat goes with it, name and all.
#[test]
fn a_picture_of_a_private_chat_is_gone_with_the_chat() {
    let (mut s, _server) = with_pictures();
    s.say("private chat");
    s.order("get me a picture of a red barn");
    let reply = s.say("1");
    let file = PathBuf::from(&reply.pictures[0].path);
    assert!(file.is_file(), "{reply:?}");
    s.say("end the private chat");
    assert!(!file.exists() && !file.parent().unwrap().exists());
}
