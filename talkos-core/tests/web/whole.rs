//! Searching the whole web with a key of one's own: a pretend Tavily, and
//! nobody's real key.

use super::*;
use talkos_core::core::keys::Secret;
use talkos_core::testing::Received;

const KEY: &str = "tvly-pretend-0123456789-only-for-a-test";
const GOLD: &str = r#"{"found":true,"words":"Plum gold traded at 4,120.50 dollars an ounce on Monday","answer":"4,120.50 dollars an ounce on Monday."}"#;

fn brings(line: &str) -> String {
    match line {
        l if l.contains("/usage") => {
            r#"{"key":{"usage":12,"limit":null},"account":{"plan_usage":12,"plan_limit":1000}}"#
        }
        l if l.contains("/search") => {
            r#"{"results":[
            {"title":"Gold today","url":"https://prices.example.com/gold","content":"Plum gold traded at 4,120.50 dollars an ounce on Monday, up from Friday."},
            {"title":"Old coins","url":"https://coins.example.org/","content":"Coins of brass are worth less than people think."},
            {"title":"Bad line","url":"http://open.example.org/","content":"4,120.50"}]}"#
        }
        _ => "{}",
    }
    .to_string()
}

fn web(status: u16) -> FakeServer {
    FakeServer::with(move |_, asked: &Received| match status {
        200 => (200, brings(&asked.line)),
        other => (other, r#"{"detail":{"error":"no"}}"#.to_string()),
    })
}

fn paste(s: &mut Setup, key: &str) -> Reply {
    s.assistant
        .handle_secret(&mut s.session, &Secret::new(key), &mut |_| {})
}

fn with_a_key(answers: &[&str]) -> (Setup, FakeServer) {
    let site = web(200);
    let mut s = setup(answers);
    s.assistant.searches_at(&site.url());
    let reply = paste(&mut s, KEY);
    assert!(reply.ok && reply.secret.is_none(), "{reply:?}");
    (s, site)
}

fn searches(site: &FakeServer) -> Vec<Received> {
    let all = site.requests();
    all.into_iter()
        .filter(|r| r.line.contains("/search"))
        .collect()
}

#[test]
fn one_box_takes_the_key_and_nothing_else_shows_it() {
    let site = web(200);
    let mut s = setup(&[]);
    s.assistant.searches_at(&site.url());
    let data = PathBuf::from(std::env::var("TALKOS_DATA_DIR").unwrap());
    let reply = s.order("add a web search key");
    assert!(reply.secret.is_some() && reply.asks, "{reply:?}");
    assert!(reply.text.contains("Tavily") && reply.text.contains("without a card"));
    let reply = paste(&mut s, "hello");
    assert!(reply.secret.is_some(), "{reply:?}");
    assert!(site.requests().is_empty());

    let reply = paste(&mut s, KEY);
    assert!(reply.ok && reply.secret.is_none(), "{reply:?}");
    assert!(reply.text.contains("12 of 1000"), "{}", reply.text);
    assert!(reply.text.contains("950"), "{}", reply.text);
    // Trying it is no search.
    assert!(searches(&site).is_empty());
    assert!(!everything_written(&data).contains(KEY));
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(data.join("search.key")).unwrap();
    assert_eq!(mode.permissions().mode() & 0o777, 0o600);

    let reply = s.order("do you have a web search key?");
    assert!(reply.text.contains("Tavily"), "{}", reply.text);
    assert!(!reply.text.contains("tvly"), "{}", reply.text);
    let reply = s.order("remove my web search key");
    assert!(reply.ok && !data.join("search.key").exists(), "{reply:?}");
}

#[test]
fn a_key_in_the_chat_goes_to_its_box() {
    let site = web(200);
    let mut s = setup(&[]);
    s.assistant.searches_at(&site.url());
    let data = PathBuf::from(std::env::var("TALKOS_DATA_DIR").unwrap());
    let reply = s.say(&format!("here is my key {KEY}"));
    assert!(
        reply.ok && reply.text.contains("whole web"),
        "{}",
        reply.text
    );
    assert!(!everything_written(&data).contains(KEY));
}

#[test]
fn a_wrong_key_is_asked_for_again_and_not_kept() {
    let site = web(401);
    let mut s = setup(&[]);
    s.assistant.searches_at(&site.url());
    let data = PathBuf::from(std::env::var("TALKOS_DATA_DIR").unwrap());
    let reply = paste(&mut s, KEY);
    assert!(
        reply.secret.is_some() && reply.text.contains("doesn't accept"),
        "{reply:?}"
    );
    assert!(!data.join("search.key").exists());
}

#[test]
fn what_changes_by_the_day_comes_from_the_web() {
    let (mut s, site) = with_a_key(&[]);
    let unknown = "I don't know what it costs today.";
    let reply = s.by_tools("what's the price of plum gold today?", &[unknown.into()]);
    assert!(
        reply.text.contains("the web, with Tavily") && reply.text.contains("plum gold"),
        "{reply:?}"
    );
    assert!(
        searches(&site).is_empty(),
        "nothing goes out before the yes"
    );
    *s.model.answers.lock().unwrap() = vec![GOLD.into()];
    let reply = s.say(&reply.choices[0].say);
    assert!(reply.text.starts_with("4,120.50 dollars"), "{reply:?}");
    assert_eq!(
        credit(&reply),
        "prices.example.com, \"Gold today\", found with Tavily today"
    );
    let sent = searches(&site);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].body.contains("\"basic\""), "{}", sent[0].body);
    let read = s.last_question();
    assert!(read.contains("only material"), "{read}");
    // A page over an open line isn't offered or read.
    assert!(!read.contains("Bad line"), "{read}");
    let list = s.order("what did you look up?");
    let list = list.details.unwrap_or_default();
    assert!(
        list.contains("Tavily") && !list.contains("4,120.50"),
        "{list}"
    );
}

#[test]
fn he_stops_before_it_can_cost_anything() {
    let (mut s, site) = with_a_key(&[GOLD]);
    let reply = s.order("at most 1 web searches a month");
    assert!(reply.ok, "{reply:?}");
    let reply = s.order("search the web for plum gold");
    assert!(reply.text.starts_with("4,120.50"), "{reply:?}");
    let reply = s.order("search the web for plum silver");
    assert!(
        !reply.ok && reply.text.contains("that's the limit"),
        "{reply:?}"
    );
    assert_eq!(searches(&site).len(), 1);
    // Only their word lets him go on.
    s.model.answers.lock().unwrap().push(GOLD.to_string());
    let more = reply.choices[0].say.clone();
    assert!(s.order(&more).ok);
    let reply = s.order("search the web for plum gold");
    assert!(reply.ok, "{reply:?}");
    assert_eq!(searches(&site).len(), 2);
}

#[test]
fn a_search_that_fails_says_why() {
    for (status, says) in [
        (401, "turned your key down"),
        (432, "used up"),
        (429, "too"),
        (500, "too"),
    ] {
        let (mut s, _good) = with_a_key(&[]);
        let site = web(status);
        s.assistant.searches_at(&site.url());
        let reply = s.order("search the web for plum gold");
        assert!(
            !reply.ok && reply.text.contains(says),
            "{status}: {reply:?}"
        );
        assert!(!reply.text.contains(KEY));
        // Never tried again by itself.
        assert_eq!(searches(&site).len(), 1, "{status}");
    }
}

#[test]
fn nothing_found_is_said_plainly() {
    let mut s = setup(&[]);
    let site = FakeServer::with(|_, asked: &Received| match asked.line.contains("usage") {
        true => (200, brings(&asked.line)),
        false => (200, r#"{"results":[]}"#.to_string()),
    });
    s.assistant.searches_at(&site.url());
    paste(&mut s, KEY);
    let reply = s.order("search the web for plum gold");
    assert!(
        !reply.ok && reply.text.contains("found nothing"),
        "{reply:?}"
    );
}

/// The encyclopedia costs nothing, so it comes first for what stays the same.
#[test]
fn the_web_helps_where_the_encyclopedia_ends() {
    let pages = encyclopedia();
    let better = r#"{"search":"plum gold","subject":"plum gold"}"#;
    let (mut s, site) = with_a_key(&[better, better, GOLD]);
    s.assistant.reads_from(&pages.url());
    let reply = s.order("look up plum gold");
    assert!(reply.text.starts_with("4,120.50"), "{reply:?}");
    assert!(!pages.requests().is_empty());
    assert_eq!(searches(&site).len(), 1);
    let read = r#"{"found":true,"words":"a folk band from the harbor town of Vell","answer":"A folk band from Vell."}"#;
    s.model.answers.lock().unwrap().push(read.to_string());
    let reply = s.order("look up pale kites");
    assert!(credit(&reply).starts_with("Wikipedia"), "{reply:?}");
    assert_eq!(searches(&site).len(), 1);
}

#[test]
fn a_key_from_brave_searches_there() {
    let site = FakeServer::with(|_, _: &Received| {
        let body = r#"{"web":{"results":[{"title":"Gold today","url":"https://prices.example.com/gold","description":"Plum gold traded at 4,120.50 dollars an ounce on Monday"}]}}"#;
        (200, body.to_string())
    });
    let mut s = setup(&[GOLD]);
    s.assistant.searches_at(&site.url());
    let reply = paste(&mut s, "BSApretend0123456789onlyforatest");
    assert!(reply.ok && reply.text.contains("Brave"), "{reply:?}");
    let reply = s.order("search the web for plum gold");
    assert!(credit(&reply).ends_with("with Brave today"), "{reply:?}");
    let sent = site.requests();
    let has_key = |r: &Received| {
        let mut heads = r.headers.iter();
        heads.any(|h| h.to_lowercase().starts_with("x-subscription-token"))
    };
    assert!(sent.iter().all(has_key), "{sent:?}");
}
