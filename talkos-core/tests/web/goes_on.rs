// ============================================================================
// File: talkos-core/tests/web/goes_on.rs
// Module: Follow-ups on something that was looked up (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Checks the question after a look-up: "who is third on that list?".
//
//   - Same pages: the next answer may stand on a page from before, and then
//     that page is shown under it like the first time.
//   - No stray numbers: "[1]" is for the program and never for the person.
//   - Figures: one that isn't on the page it is said to be from goes back to
//     whoever wrote it, so figures of two pages never make one ranking.
//
// The two pages are made up. They rank the same three states by other figures,
// which is what real pages do when one counts nine months and one a year.
// ============================================================================

use super::*;
use talkos_core::core::keys::Secret;

// ============================================================================
// A pretend web
// ============================================================================

/// Nine months on the first page and a whole year on the second one.
const TWO_LISTS: &str = r#"{"results":[
    {"title":"Honey by state, first nine months","url":"https://bees.example.org/nine",
     "content":"Honey in the first three quarters of 2024: Ohio 14.2 million pounds, Iowa 13.4 million, Utah 11.9 million."},
    {"title":"Honey in all of 2023","url":"https://hives.example.com/year",
     "content":"Honey in 2023: Ohio 18.8 million pounds, Iowa 17.1 million, Utah 14.0 million."}]}"#;

/// What the search brings for a question that is about Texas.
const TEXAS: &str = r#"{"results":[
    {"title":"Honey in Texas","url":"https://texas.example.com/honey",
     "content":"Texas made 7.3 million pounds of honey in 2024."}]}"#;

/// All games of a team that doesn't exist.
const GAMES: &str = r#"{"results":[
    {"title":"Kites 2026 schedule","url":"https://kites.example.com/games",
     "content":"December 20, 2026: Kites 31, Terns 30. December 25, 2026: Herons 24, Kites 20."}]}"#;

/// Starts an assistant with a pretend search site, and lets it look things up
/// without a question each time. Returns the site too, which counts requests.
fn with_two_lists() -> (Setup, FakeServer) {
    let site = FakeServer::with(|_, asked| {
        let body = match asked.line.contains("/search") {
            true if asked.body.contains("Texas") => TEXAS,
            true if asked.body.contains("Kites") => GAMES,
            true => TWO_LISTS,
            false => {
                r#"{"key":{"usage":1,"limit":null},"account":{"plan_usage":1,"plan_limit":1000}}"#
            }
        };
        (200, body.to_string())
    });
    let mut s = setup(&[]);
    s.assistant.searches_at(&site.url());
    let key = Secret::new("tvly-pretend-0123456789-only-for-a-test");
    s.assistant.handle_secret(&mut s.session, &key, &mut |_| {});
    s.order("always look things up without asking me");
    (s, site)
}

/// Asks the first question, whose answer stands on page 1 of two.
fn asks_who_is_first(s: &mut Setup) -> Reply {
    let all = [
        looks("Which state makes the most honey?"),
        "Ohio, with 14.2 million pounds in the first three quarters of 2024 [1].".into(),
    ];
    s.by_tools("wich state makes the most honey", &all)
}

/// How many searches went out so far.
fn searches(site: &FakeServer) -> usize {
    let all = site.requests();
    all.iter().filter(|r| r.line.contains("/search")).count()
}

// ============================================================================
// Tests
// ============================================================================

/// The page stays the same one, with its tag and without its number.
#[test]
fn the_next_question_is_about_the_same_page() {
    let (mut s, site) = with_two_lists();
    let first = asks_who_is_first(&mut s);
    assert_eq!(from(&first), ["Honey by state, first nine months"]);
    let sent = searches(&site);

    let says = "Utah is third, with 11.9 million pounds. [1]";
    let reply = s.by_tools("ok and whos 3rd on that list", &[says.into()]);
    assert_eq!(reply.text, "Utah is third, with 11.9 million pounds.");
    assert_eq!(from(&reply), ["Honey by state, first nine months"]);
    // Whoever answers knows which page "that list" is.
    let read = s.last_question();
    assert!(read.contains("page [1] (bees.example.org)"), "{read}");
    // Nothing had to be searched for once more.
    assert_eq!(searches(&site), sent);

    // It forgot the number, and the page is found by what it says.
    let reply = s.by_tools("and 2nd", &["Iowa, with 13.4 million pounds.".into()]);
    assert_eq!(from(&reply), ["Honey by state, first nine months"]);
}

/// A year's figure in a ranking of nine months: it goes back, and what comes
/// then is what stands there.
#[test]
fn a_figure_of_another_page_goes_back() {
    let (mut s, _site) = with_two_lists();
    asks_who_is_first(&mut s);
    let all = [
        "Utah is third, with about 14 million pounds in 2024. [1]".to_string(),
        "Utah is third, with 11.9 million pounds. [1]".into(),
    ];
    let reply = s.by_tools("ok and whos 3rd on that list", &all);
    assert_eq!(reply.text, "Utah is third, with 11.9 million pounds.");
    let asked = s.last_question();
    assert!(asked.contains("14 isn't on page [1]"), "{asked}");
}

/// Whoever insists gets no page under it, since none says so.
#[test]
fn no_page_stands_under_a_figure_that_it_doesnt_have() {
    let (mut s, _site) = with_two_lists();
    asks_who_is_first(&mut s);
    let says = "Utah is third, with 15.5 million pounds. [1]".to_string();
    let reply = s.by_tools("whos 3rd", &[says.clone(), says.clone(), says]);
    assert_eq!(reply.text, "Utah is third, with 15.5 million pounds.");
    assert!(from(&reply).is_empty(), "{reply:?}");
}

/// A second look in the same chat counts on, so one number is one page.
#[test]
fn a_new_look_brings_new_numbers() {
    let (mut s, _site) = with_two_lists();
    asks_who_is_first(&mut s);
    let all = [
        looks("How much honey does Texas make?"),
        "7.3 million pounds in 2024 [3], and Ohio has 14.2 million [1].".into(),
    ];
    let reply = s.by_tools("what about texas", &all);
    assert_eq!(
        reply.text,
        "7.3 million pounds in 2024, and Ohio has 14.2 million."
    );
    assert_eq!(
        from(&reply),
        ["Honey in Texas", "Honey by state, first nine months"]
    );
}

/// Other talk in the same chat keeps its brackets, and gets no page.
#[test]
fn talk_about_something_else_is_left_alone() {
    let (mut s, _site) = with_two_lists();
    asks_who_is_first(&mut s);
    let code = "Like this:\n```\nlist[1]\n```";
    let reply = s.by_tools("how do i get the 2nd one in python", &[code.into()]);
    assert_eq!(reply.text, code);
    assert!(from(&reply).is_empty(), "{reply:?}");
    // A number that no page has goes out all the same.
    let reply = s.by_tools("and why is that", &["Bees like clover. [7]".into()]);
    assert_eq!(reply.text, "Bees like clover.");
    let reply = s.by_tools("thx", &["Any time.".into()]);
    assert!(from(&reply).is_empty(), "{reply:?}");
    // Another chat knows nothing of those pages.
    s.order("new chat");
    let says = "The second one is 5.";
    let reply = s.by_tools("which one is the second", &[says.into()]);
    assert!(from(&reply).is_empty(), "{reply:?}");
    assert!(!s.last_question().contains("bees.example.org"));
}

/// "The game before that" with the last answer once more: whoever wrote it is
/// told what day that was, and looks again.
#[test]
fn the_one_before_is_another_one() {
    let (mut s, site) = with_two_lists();
    let all = [
        looks("Did the Kites win their last game?"),
        "No, they lost to the Herons on December 25, 2026 [1].".into(),
    ];
    s.by_tools("did the kites win there last game", &all);
    s.by_tools("what was teh score", &["24-20 for the Herons [1].".into()]);
    let all = [
        looks("Who won the game before that?"),
        looks("What was the Kites game before December 25, 2026?"),
        "That was also on December 25, 2026, 24-20 for the Herons [1].".into(),
        "They beat the Terns 31-30 on December 20, 2026 [1].".into(),
    ];
    let reply = s.by_tools("what about the game before that?", &all);
    assert_eq!(
        reply.text,
        "They beat the Terns 31-30 on December 20, 2026."
    );
    assert_eq!(from(&reply), ["Kites 2026 schedule"]);
    // A question that nobody out there understands was written once more first.
    let sent = site.requests();
    let went = |words: &str| sent.iter().any(|r| r.body.contains(words));
    assert!(!went("Who won the game before that"), "{sent:?}");
    let asked = s.last_question();
    let day = "The last answer was about December 25, 2026.";
    assert!(asked.matches(day).count() >= 2, "{asked}");
}

/// The note is only a note. An answer that stays the same is the answer.
#[test]
fn whoever_answers_may_stay_with_it() {
    let (mut s, _site) = with_two_lists();
    asks_who_is_first(&mut s);
    let says = "Yes, Ohio makes the most [1].".to_string();
    let reply = s.by_tools("are you sure", &[says.clone(), says]);
    assert_eq!(reply.text, "Yes, Ohio makes the most.");
    assert_eq!(from(&reply), ["Honey by state, first nine months"]);
}

// END OF FILE
