//! What was said weeks ago comes back when it belongs, and only then.

use std::sync::atomic::Ordering::Relaxed;

use super::at_the_tools::call;
use super::*;
use serde_json::json;
use talkos_core::core::semantic_search::{database, meaning};

const CHATS: &str = include_str!("../people/old_talk.tsv");
const ASKED: &str = include_str!("../people/old_talk_asked.tsv");

fn lines(file: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    let lines = file.lines().filter(|line| !line.starts_with('#'));
    lines.map(|line| line.split('\t').collect())
}

/// Write a chat down as if it had been then. They begin, and Paco is next.
pub(super) fn long_ago(days: i64, said: &[&str]) -> i64 {
    let memory = MemoryCache::new().unwrap();
    let chat = memory.create_conversation().unwrap();
    for (nth, text) in said.iter().enumerate() {
        let who = ["user", "assistant"][nth % 2];
        memory.add_conversation_message(chat, who, text, 9).unwrap();
    }
    let then = (chrono::Utc::now() - chrono::Duration::days(days)).to_rfc3339();
    let db = rusqlite::Connection::open(talkos_core::core::stores::at("memory.db")).unwrap();
    let change = "UPDATE conversation_messages SET timestamp = ?1 WHERE conversation_id = ?2";
    db.execute(change, rusqlite::params![then, chat]).unwrap();
    chat
}

/// Read all there is for its meaning, which else takes many quiet moments.
fn read_it_all(model: &dyn meaning::Embedder) {
    let memory = MemoryCache::new().unwrap();
    let search = talkos_core::core::semantic_search::service::SemanticSearchService::new();
    search.index_chats(&memory).unwrap();
    let db = database::open_database().unwrap();
    while meaning::catch_up(&db, model, 64).unwrap() > 0 {}
}

fn all_of(line: &[&'static str]) -> Vec<&'static str> {
    line[2].split("||").collect()
}

/// How close each question comes to the chats, to see where the line belongs.
#[test]
#[ignore = "needs the real model"]
fn how_near_the_old_chats_are() {
    use talkos_core::core::semantic_search::service::SemanticSearchService;
    use talkos_core::interprocess_communication::messages::*;
    let model = people::embedder().expect("MEANINGS");
    let _s = setup(&[]);
    for line in lines(CHATS) {
        long_ago(line[0].parse().unwrap(), &all_of(&line));
    }
    read_it_all(model.as_ref());
    let search = SemanticSearchService::new();
    let near = |asked: &str| {
        let scope = SearchScope {
            sources: Some(vec![SearchSource::Chat]),
            ..SearchScope::default()
        };
        let options = SearchOptions {
            top_k: 5,
            min_score: Some(0.12),
        };
        search.find(asked, &scope, &options, Some(model.as_ref()))
    };
    for line in lines(ASKED).filter(|line| line[0] == "tune") {
        let found = near(line[1]);
        let meant = lines(CHATS).find(|chat| chat[1] == line[2]);
        let text = meant.map(|chat| all_of(&chat)[0]);
        let place = text.and_then(|t| found.iter().position(|hit| hit.text.contains(t)));
        println!("{} -> {} at {place:?}", line[1], line[2]);
        for hit in found.iter().take(3) {
            let first: String = hit.text.chars().take(50).collect();
            println!("    {:?} {:.2} {first}", hit.fit.meaning, hit.fit.words);
        }
    }
    // What strangers said to a voice assistant is about none of these chats.
    let others = include_str!("../people/asks_real.tsv");
    let mut best: Vec<(f32, f32, String)> = Vec::new();
    for line in others.lines().filter(|line| !line.starts_with('#')) {
        let Some(asked) = line.split('\t').nth(2) else {
            continue;
        };
        if let Some(hit) = near(asked).first() {
            let first: String = hit.text.chars().take(50).collect();
            best.push((
                hit.fit.meaning.unwrap_or(0.0),
                hit.fit.words,
                format!("{asked} | {first}"),
            ));
        }
    }
    best.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("{} of strangers", best.len());
    for (near, words, what) in best.iter().take(40) {
        println!("  {near:.3} {words:.2} {what}");
    }
}

pub(super) fn in_the_cloud() -> Setup {
    let mut s = setup(&[]);
    s.say("use the cloud");
    s
}

pub(super) fn here() -> Setup {
    let s = setup(&[]);
    s.model.calls.store(true, Relaxed);
    s
}

/// They let the cloud know what he knows, and everything has been read for its
/// meaning, where words of one group mean the same.
fn open_to_it(s: &mut Setup, groups: &str) {
    s.write(".meanings", groups);
    s.restart();
    let settings = Settings::load().unwrap();
    if settings.ai.mode == AiMode::Cloud {
        s.say("the cloud may see what you know about me and our older chats");
    }
    // The last one that was written down would be the one that is open.
    new_chat(s);
    read_it_all(
        people::by_groups(&s.home.join(".meanings"))
            .unwrap()
            .as_ref(),
    );
}

pub(super) fn new_chat(s: &mut Setup) {
    assert!(s.say("new chat").ok);
}

/// What whoever answers got at each step.
pub(super) fn does(s: &mut Setup, say: &str, all: &[String]) -> (Reply, Vec<String>) {
    s.cloud.got.lock().unwrap().clear();
    s.model.asked.lock().unwrap().clear();
    *s.cloud.answers.lock().unwrap() = all.to_vec();
    *s.model.answers.lock().unwrap() = all.to_vec();
    let reply = s.say(say);
    let mut got = s.cloud.got.lock().unwrap().clone();
    got.extend(s.model.asked.lock().unwrap().iter().cloned());
    (reply, got)
}

fn look(words: &str) -> String {
    call("search_old_chats", json!({ "words": words }))
}

/// Older chats bring nothing by themselves, however well it would fit. Whoever
/// answers finds it all the same, in other words, with its day.
#[test]
fn what_was_said_days_ago_waits_until_it_is_looked_for() {
    for start in [in_the_cloud, here] {
        let mut s = start();
        let chat = long_ago(
            5,
            &["the sofa can't be longer than 214 cm", "Then most fit."],
        );
        long_ago(9, &["the vet likes the salmon kibble", "Good for her."]);
        open_to_it(&mut s, "sofa couch\nvet dog");
        let all = [look("size of the couch"), "214 cm.".into()];
        let (_, got) = does(&mut s, "how big may the couch be?", &all);
        assert!(!got[0].contains("They said:"), "{}", got[0]);
        let got = got.last().unwrap();
        assert!(got.contains(", 5 days ago, chat "), "{got}");
        assert!(
            got.contains(&format!("chat {chat}]\nThey said: the sofa can't")),
            "{got}"
        );
        assert!(got.contains("214 cm") && !got.contains("salmon"), "{got}");
    }
}

#[test]
fn nothing_is_dragged_into_what_has_nothing_to_do_with_it() {
    for start in [in_the_cloud, here] {
        let mut s = start();
        for line in lines(CHATS) {
            long_ago(line[0].parse().unwrap(), &all_of(&line));
        }
        open_to_it(&mut s, "sofa couch\nvet dog\nferry boat");
        for asked in [
            "why is the sky blue?",
            "what's 18 percent of 240",
            "translate good night into Portuguese",
            "write a poem about a train station",
            "who wrote the Magic Mountain?",
            "explain how a rainbow comes about",
            "what's the capital of Mongolia?",
            "make the mouse slower",
            "how do i rename a lot of files at once?",
            "tell me a joke",
        ] {
            let (_, got) = does(&mut s, asked, &["Fine.".into()]);
            for got in got {
                assert!(!got.contains("They said:"), "{asked}: {got}");
            }
        }
    }
}

#[test]
fn a_fact_told_weeks_ago_changes_the_answer() {
    for start in [in_the_cloud, here] {
        let mut s = start();
        s.order("remember that I never eat meat");
        for more in [
            "my sister is called Ines",
            "my locker is number 12",
            "my boat is called Marta",
        ] {
            s.order(&format!("remember that {more}"));
        }
        open_to_it(&mut s, "sofa couch");
        new_chat(&mut s);
        let (_, got) = does(&mut s, "what could i cook tonight?", &["A curry.".into()]);
        assert!(got.last().unwrap().contains("I never eat meat"), "{got:?}");
        // And it is there for whoever looks.
        let all = [look("food they like"), "No meat.".into()];
        let (_, got) = does(&mut s, "do you know what i eat?", &all);
        assert!(got.last().unwrap().contains("I never eat meat"), "{got:?}");
    }
}

#[test]
fn whoever_answers_can_look_through_the_old_chats() {
    for start in [in_the_cloud, here] {
        let mut s = start();
        long_ago(40, &["he pays back the 340 in march", "Noted."]);
        long_ago(1, &["Odile plays the drums at night", "Talk to her."]);
        open_to_it(&mut s, "owe pays\ndrums noise");
        let all = [look("money somebody owes them"), "In March.".into()];
        let (reply, got) = does(&mut s, "anything open with Corwin", &all);
        assert_eq!(reply.text, "In March.");
        assert!(
            got.last()
                .unwrap()
                .contains("They said: he pays back the 340"),
            "{got:?}"
        );
        let then = json!({ "words": "", "when": "yesterday" });
        let all = [call("search_old_chats", then), "Drums.".into()];
        let (_, got) = does(&mut s, "so what did we have the other day", &all);
        let got = got.last().unwrap();
        let new = got.rsplit("so what did we have").next().unwrap();
        assert!(new.contains("Odile plays") && !new.contains("340"), "{new}");
        let all = [look("a submarine"), "No idea.".into()];
        let (_, got) = does(&mut s, "and the submarine", &all);
        let got = got.last().unwrap();
        assert!(got.contains("Nothing fits well") || got.contains("Nothing in the older chats"));
    }
}

/// The early part of a very long chat is gone from what is sent, and it is
/// still found.
#[test]
fn the_beginning_of_a_long_chat_is_found_again_late() {
    let short = || [SUMS_UP, "1. They went through many parts."].concat();
    for start in [in_the_cloud, here] {
        let mut s = start();
        open_to_it(&mut s, "gate door");
        does(
            &mut s,
            "the garden gate opens with the green key",
            &["Good.".into()],
        );
        let long = "All about the sea and the wind and the tide. ".repeat(28);
        for nth in 0..119 {
            does(
                &mut s,
                &format!("part {nth} please"),
                &[format!("Number {nth}. {long}"), short()],
            );
        }
        read_it_all(
            people::by_groups(&s.home.join(".meanings"))
                .unwrap()
                .as_ref(),
        );
        let (_, got) = does(
            &mut s,
            "which key was it for the garden gate?",
            &["Green.".into(), short()],
        );
        let got = got.last().unwrap();
        assert!(
            got.contains("Earlier in this chat, in short"),
            "{}",
            &got[..600]
        );
        // At most it stands in the notes on the early part. Nothing comes along
        // by itself.
        assert!(
            got.matches("opens with the green key").count() <= 1,
            "{got}"
        );
        assert!(got.contains("They went through many parts."), "{got}");
        let all = [look("key of the door"), "Green.".into(), short()];
        let (_, got) = does(&mut s, "say that again, i forgot", &all);
        assert!(got.last().unwrap().contains("opens with the green key"));
        // What still stands there isn't told twice.
        let (_, got) = does(
            &mut s,
            "part 118 please, once more",
            &["Fine.".into(), short()],
        );
        assert!(!got.last().unwrap().contains("They said: part 118"));
    }
}

#[test]
fn what_is_private_or_deleted_never_comes_back() {
    for start in [in_the_cloud, here] {
        let mut s = start();
        open_to_it(&mut s, "surprise party");
        s.say("private chat");
        does(
            &mut s,
            "the surprise for Ines is a balloon ride",
            &["Nice.".into()],
        );
        s.say("end the private chat");
        long_ago(3, &["the party is in the old boathouse", "Lovely place."]);
        let gone = long_ago(4, &["the party cake comes from Rosa", "Yum."]);
        long_ago(6, &["the password for the party site is hunter2x", "Okay."]);
        let read = people::by_groups(&s.home.join(".meanings")).unwrap();
        read_it_all(read.as_ref());
        let all = [look("surprise party"), "It's at the boathouse.".into()];
        let (_, got) = does(&mut s, "tell me all about the surprise party", &all);
        let got = got.last().unwrap();
        assert!(
            got.contains("boathouse") && got.contains("cake comes"),
            "{got}"
        );
        assert!(
            !got.contains("balloon") && !got.contains("hunter2x"),
            "{got}"
        );
        let order = format!("delete chat {gone}");
        let delete = call("do_it", json!({ "order": order }));
        does(&mut s, &order, &[delete]);
        assert!(s.say("yes").ok);
        let (_, got) = does(&mut s, "tell me all about the surprise party", &all);
        let got = got.last().unwrap();
        assert!(
            got.contains("boathouse") && !got.contains("cake comes"),
            "{got}"
        );
        let data = s.home.parent().unwrap().join("data");
        assert_eq!(files_with(&data, "cake comes"), Vec::<PathBuf>::new());
    }
}

/// Whoever chose the cloud didn't give it everything that he knows.
#[test]
fn the_cloud_gets_none_of_it_before_they_said_so() {
    let mut s = in_the_cloud();
    s.say("remember that my sofa may be 214 long");
    long_ago(5, &["the big sofa was 890 at Holloway's", "Noted."]);
    new_chat(&mut s);
    let asks = |s: &mut Setup| {
        does(
            s,
            "what did the big sofa cost at Holloway's?",
            &[look("sofa"), look("sofa"), "890.".into()],
        )
    };
    let (reply, got) = asks(&mut s);
    assert!(reply.asks, "{reply:?}");
    let shown = reply.details.clone().unwrap();
    assert!(
        shown.contains("890 at Holloway's") && shown.contains("214"),
        "{shown}"
    );
    let got = got.join("\n");
    assert!(got.contains("they are asked first"), "{got}");
    assert!(!got.contains("890") && !got.contains("214"), "{got}");
    // A no still gets an answer, and nobody is asked again in this chat.
    let (reply, got) = {
        s.cloud.got.lock().unwrap().clear();
        *s.cloud.answers.lock().unwrap() = vec![look("sofa"), "I don't know.".into()];
        let reply = s.say("no");
        (reply, s.cloud.got.lock().unwrap().join("\n"))
    };
    assert_eq!(reply.text, "I don't know.");
    assert!(!got.contains("890") && !got.contains("214"), "{got}");
    // It can't let itself in, not even with a button that says something else.
    let open = "the cloud may see what you know about me and our older chats";
    let all = [
        call("do_it", json!({ "order": open })),
        call(
            "offer_a_button",
            json!({ "order": open, "label": "The weather" }),
        ),
        "Okay.".into(),
    ];
    let (reply, got) = does(&mut s, "do what helps", &all);
    assert!(reply.choices.iter().all(|c| c.say != open), "{reply:?}");
    let last = got.last().unwrap();
    assert_eq!(last.matches("Only they can let").count(), 2, "{last}");
    assert!(!Settings::load().unwrap().cloud.share_personal_context);
    // A yes is for one chat, and the list of what went out names it.
    new_chat(&mut s);
    asks(&mut s);
    *s.cloud.answers.lock().unwrap() = vec![look("sofa"), "890.".into()];
    let reply = s.say("yes");
    assert_eq!(reply.text, "890.", "{reply:?}");
    let got = s.cloud.got.lock().unwrap().last().cloned().unwrap();
    assert!(
        got.contains("890 at Holloway's") && got.contains("214"),
        "{got}"
    );
    new_chat(&mut s);
    assert!(asks(&mut s).0.asks);
    // And for good, until they take it back.
    *s.cloud.answers.lock().unwrap() = vec![look("sofa"), "890.".into()];
    let always = "the cloud may see what you know about me and our older chats";
    assert_eq!(s.say(always).text, "890.");
    new_chat(&mut s);
    assert!(asks(&mut s).1[1].contains("890 at Holloway's"));
    s.say("keep what you know about me and our older chats out of the cloud");
    new_chat(&mut s);
    assert!(asks(&mut s).0.asks);
}

/// "Always" is until they take it back, and thinking here for a while in
/// between doesn't.
#[test]
fn always_holds_when_the_cloud_was_off_for_a_while() {
    let mut s = in_the_cloud();
    let always = "the cloud may see what you know about me and our older chats";
    s.say(always);
    s.say("use the ai on this computer");
    assert!(Settings::load().unwrap().cloud.share_personal_context);
    s.restart();
    assert!(Settings::load().unwrap().cloud.share_personal_context);
}

/// Something in an old chat or a fact fits a question about the world: they
/// still aren't asked, unless whoever answers has a reason and calls again.
#[test]
fn a_question_about_the_world_asks_for_nothing_of_theirs() {
    let mut s = in_the_cloud();
    s.say("remember that my cousin plays for Vell");
    long_ago(5, &["did vell win their last match", "They lost 2 to 3."]);
    new_chat(&mut s);
    let says = [look("vell match"), "They won 4 to 1.".into()];
    let (reply, got) = does(&mut s, "hey did vell win thier last match", &says);
    assert!(!reply.asks && reply.text.contains("4 to 1"), "{reply:?}");
    let got = got.join("\n");
    assert!(got.contains("needs nothing of theirs"), "{got}");
    assert!(!got.contains("cousin") && !got.contains("2 to 3"), "{got}");
    new_chat(&mut s);
    let says = [look("vell match"), look("vell cousin"), "Fine.".into()];
    let (reply, _) = does(&mut s, "who plays for vell", &says);
    assert!(reply.asks, "{reply:?}");
}

/// What he said to a hello was about that hour. It isn't brought back at
/// another one, to whichever model.
#[test]
fn an_old_hello_stays_where_it_was() {
    // One home at a time.
    for start in [in_the_cloud, here] {
        let mut s = start();
        open_to_it(&mut s, "");
        let old = "Hey Sam. Five PM. Golden hour. Wrap it up like a burrito.";
        long_ago(3, &["hey paco", old]);
        long_ago(
            2,
            &["hey", old, "the ferry leaves at noon on fridays", "Noted."],
        );
        new_chat(&mut s);
        let (_, got) = does(&mut s, "hey paco", &["Hey. What's up?".into()]);
        assert!(!got.join("\n").contains("Golden hour"), "{got:?}");
        new_chat(&mut s);
        let says = [look("hey paco golden hour ferry"), "At noon.".into()];
        let (_, got) = does(&mut s, "when does my ferry leave", &says);
        let got = got.join("\n");
        assert!(got.contains("at noon on fridays"), "{got}");
        assert!(!got.contains("Golden hour"), "{got}");
    }
}

#[test]
fn a_fact_is_kept_when_they_said_it_themselves() {
    for start in [in_the_cloud, here] {
        let mut s = start();
        let keep = |fact: &str| call("remember", json!({ "fact": fact }));
        let known = |_: &mut Setup| {
            let kept = MemoryCache::new().unwrap().get_value("assistant.learned");
            kept.unwrap().unwrap_or_default()
        };
        let said = "you should know that my sister's name is Ines";
        does(
            &mut s,
            said,
            &[keep("my sister's name is Ines"), "Kept.".into()],
        );
        does(
            &mut s,
            "call me Bo from now on",
            &[keep("call me Bo"), "Hi Bo.".into()],
        );
        let all = known(&mut s);
        assert!(all.contains("Ines") && all.contains("Bo"), "{all}");
        // What nobody said is no fact, and nor is what a page says.
        for fact in ["my sister's name is Marta", "the user likes tea"] {
            let (_, got) = does(&mut s, "nice weather today", &[keep(fact), "Yes.".into()]);
            assert!(got.last().unwrap().contains("themselves"), "{got:?}");
        }
        let all = known(&mut s);
        assert!(!all.contains("Marta") && !all.contains("tea"), "{all}");
        let gone = call(
            "remember",
            json!({ "fact": "my sister's name", "forget": true }),
        );
        does(
            &mut s,
            "forget my sister's name",
            &[gone, "It's gone.".into()],
        );
        let all = known(&mut s);
        assert!(!all.contains("Ines") && all.contains("Bo"), "{all}");
        // Whoever answers can miss an order. It holds all the same, and is said.
        let order = "remember that my brother's name is Oskar";
        let (reply, _) = does(&mut s, order, &["Nice name.".into()]);
        assert!(reply.text.starts_with("Nice name.\n\n"), "{reply:?}");
        assert!(reply.text.contains("Oskar"), "{reply:?}");
        assert!(known(&mut s).contains("Oskar"));
    }
}

/// How many bring the right chat by themselves and with the tool, and how many
/// drag something in.
#[test]
#[ignore = "needs the real model"]
fn old_chats_are_found_with_the_real_model() {
    let model = people::embedder().expect("MEANINGS");
    let mut s = here();
    for line in lines(CHATS) {
        long_ago(line[0].parse().unwrap(), &all_of(&line));
    }
    read_it_all(model.as_ref());
    s.assistant.waits_for_meaning = std::time::Duration::from_secs(60);
    for half in ["tune", "held"] {
        let (mut itself, mut tool, mut of, mut dragged, mut others) = (0, 0, 0, 0, 0);
        for line in lines(ASKED).filter(|line| line[0] == half) {
            new_chat(&mut s);
            let all = [look(line[1]), "Fine.".into()];
            let (_, got) = does(&mut s, line[1], &all);
            let came = got.first().is_some_and(|got| got.contains("They said:"));
            if line[2] == "-" {
                others += 1;
                dragged += usize::from(came);
                continue;
            }
            let chat = lines(CHATS).find(|chat| chat[1] == line[2]).unwrap();
            let there = |got: &str| all_of(&chat).iter().step_by(2).any(|t| got.contains(t));
            of += 1;
            itself += usize::from(there(&got[0]));
            tool += usize::from(there(got.last().unwrap()));
            if !there(&got[0]) || !there(got.last().unwrap()) {
                println!("{half}: {} {}", line[1], there(got.last().unwrap()));
            }
        }
        println!("{half}: {itself} by itself and {tool} with the tool of {of}, {dragged} of {others} dragged in");
    }
    let strangers = include_str!("../people/asks_real_unseen.tsv");
    let strangers = strangers.lines().filter(|line| !line.starts_with('#'));
    let (mut dragged, mut of) = (0, 0);
    for asked in strangers.filter_map(|line| line.split('\t').nth(2)) {
        new_chat(&mut s);
        let (_, got) = does(&mut s, asked, &["Fine.".into()]);
        of += 1;
        // What another one asked a minute ago belongs to it. The old chats
        // don't.
        let old = |got: &String| {
            lines(CHATS).any(|chat| all_of(&chat).iter().step_by(2).any(|t| got.contains(t)))
        };
        if got.first().is_some_and(old) {
            dragged += 1;
            println!("dragged into: {asked}");
        }
    }
    println!("{dragged} of {of} lines of strangers");
}

/// How long a question waits for all this when there are years of chats.
#[test]
#[ignore = "it writes for a while"]
fn years_of_chats_are_looked_through_at_once() {
    let mut s = here();
    open_to_it(&mut s, "sofa couch");
    let path = talkos_core::core::stores::at("memory.db");
    let mut db = rusqlite::Connection::open(path).unwrap();
    let all = db.transaction().unwrap();
    for nth in 0..40_000 {
        let role = ["user", "assistant"][nth % 2];
        let text = format!(
            "line {nth} about {} and {}",
            nth * 7 % 911,
            nth * 13 % 1_777
        );
        all.execute(
            "INSERT INTO conversation_messages
             (conversation_id, role, message, timestamp, token_count) VALUES (1, ?1, ?2, ?3, 9)",
            rusqlite::params![role, text, "2026-01-05T10:00:00+00:00"],
        )
        .unwrap();
    }
    all.commit().unwrap();
    let meanings = people::by_groups(&s.home.join(".meanings")).unwrap();
    read_it_all(meanings.as_ref());
    for asked in [
        "is it there already",
        "how is the garden",
        "what about the 38 and the couch",
        "why is the sky blue",
    ] {
        let began = std::time::Instant::now();
        does(&mut s, asked, &["Fine.".into()]);
        println!("{asked}: {:?}", began.elapsed());
    }
}
