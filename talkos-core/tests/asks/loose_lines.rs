// ============================================================================
// File: talkos-core/tests/asks/loose_lines.rs
// Module: Loose Lines (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A line in somebody's own words, with a bit of an order in it. With an AI
// there it gets all of it, letter by letter, and nothing acts before it. With
// none, nothing happens at all.
// ============================================================================

use super::*;
use std::sync::atomic::Ordering::Relaxed;

/// Lines that have a word like "delete" or "volume" in them, and are no order.
const LINES: &[&str] = &[
    "ugh the volume of work is killing me, 30 emails before lunch",
    "dark mode is what my cousin calls her moods lol",
    "so my brother said he'd delete everything if the band splits up",
    "could u sort of make this thing less bright, my head hurts",
    "Should I open the window or the door first when it's smoky?",
    "the trash needs to go out tmrw, dont let me forget",
    "lock the screen door, that's what gran always says",
    "wifi at the cabin was awful, turned it off after an hour",
    "what if i restart my whole career at 45",
    "move the meeting notes somewhere i'll actually see them??",
    "kill the lights, camera, action!!",
    "I want to shut down the rumor about the boathouse",
    "remind me why we ever moved to the coast",
    "mute people are treated so badly in that film",
    "pls get rid of the old invoices, not the 2030 ones tho",
    "Firefox the animal, not the browser: is it really a panda",
    "install a shelf over the sink, how hard can it be",
    "everything is so tiny on here i can barely read it",
    "um can you like do the thing with the two windows again",
    "play it cool, that's my only advice for the audition",
    "timer went off and the bread is still raw :(",
    "no idea where the garden list went, i had it yesterday",
    "she told me to undo that knot with a fork",
    "bluetooth headphones or wired ones for a night train?",
    "empty promises and an empty trash can, what a day",
    "make the letter to ines sound less angry",
    "update: the ferry was late, we slept in the car",
    "background check for the new flat, what do they look at",
    "stop. just stop. nobody rename anything until i'm back",
    "copy that, over and out",
];

/// Somebody's home, with things in it that some of the lines seem to name.
fn at_home() -> Setup {
    let mut s = setup(&[]);
    s.order("call me Sam");
    s.order("add milk to my shopping list");
    for (setting, value) in [
        ("org.gnome.desktop.interface color-scheme", "'default'"),
        ("org.gnome.desktop.interface text-scaling-factor", "1.0"),
        ("org.gnome.desktop.notifications show-banners", "true"),
        ("volume", "0.50"),
    ] {
        s.setting(setting, value);
    }
    s.write("Documents/invoices 2030.txt", "paid");
    s.write("Documents/letter to ines.txt", "dear Ines");
    s.write("Documents/meeting notes.txt", "bring cake");
    s
}

/// Returns all that could have become another one, as one text: files,
/// settings, what is known about the person, and the commands that ran. Two of
/// them are the same only when nothing happened in between.
fn how_it_is(s: &Setup) -> String {
    let files = std::process::Command::new("bash")
        .args([
            "-c",
            "find . -not -path './.*' -printf '%p %y %s %m %T@\\n' | sort",
        ])
        .current_dir(&s.home)
        .output()
        .unwrap();
    let mut settings: Vec<_> = s
        .runner
        .settings
        .lock()
        .unwrap()
        .clone()
        .into_iter()
        .collect();
    settings.sort();
    let facts = MemoryCache::new().unwrap().load_character_settings();
    let ran = s.runner.pretended.lock().unwrap().clone();
    let own = Settings::load().unwrap();
    let files = String::from_utf8(files.stdout).unwrap();
    format!("{files}\n{settings:?}\n{own:?}\n{facts:?}\n{ran:?}")
}

/// The model on this computer gets each line once and unchanged at the end of
/// its request, and nothing has happened.
#[test]
fn it_reaches_the_ai_as_it_was_typed() {
    let mut s = at_home();
    s.has_tools();
    for line in LINES {
        s.say("new chat");
        let before = how_it_is(&s);
        let reply = s.by_tools(line, &["Hm, tell me more.".into()]);
        assert_eq!(reply.text, "Hm, tell me more.", "{line}: {reply:?}");
        let asked = s.model.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 1, "{line}: read before it was answered");
        assert!(asked[0].ends_with(&["\n", line].concat()), "{line}");
        assert_eq!(asked[0].matches(line).count(), 1, "{line}");
        assert!(reply.used.is_empty() && reply.choices.is_empty(), "{line}");
        assert_eq!(how_it_is(&s), before, "{line}");
    }
}

/// The same for the cloud.
#[test]
fn the_one_in_the_cloud_gets_it_the_same_way() {
    let mut s = at_home();
    s.say("use the cloud");
    for line in LINES {
        s.say("new chat");
        let before = how_it_is(&s);
        s.cloud.got.lock().unwrap().clear();
        let reply = s.say(line);
        assert_eq!(reply.text, "cloudy", "{line}: {reply:?}");
        let got = s.cloud.got.lock().unwrap().clone();
        assert_eq!(got.len(), 1, "{line}");
        assert!(got[0].ends_with(&["\n", line].concat()), "{line}");
        assert_eq!(how_it_is(&s), before, "{line}");
    }
}

/// Without any AI Paco says that there is none, offers a few orders that work,
/// and nothing has happened.
#[test]
fn with_nobody_there_nothing_happens_and_that_is_said() {
    let mut s = at_home();
    assert!(!s.model.calls.load(Relaxed));
    for line in LINES {
        s.say("new chat");
        let before = how_it_is(&s);
        let reply = s.say(line);
        assert!(!reply.ok && !reply.asks, "{line}: {reply:?}");
        assert!(
            reply.text.contains("no language model"),
            "{line}: {reply:?}"
        );
        assert!(!reply.text.contains('\n'), "{line}: {reply:?}");
        assert!((1..=3).contains(&reply.choices.len()), "{line}: {reply:?}");
        for button in &reply.choices {
            assert!(s.assistant.knows_the_order(&button.say), "{button:?}");
        }
        assert_eq!(how_it_is(&s), before, "{line}");
    }
}

/// `split` is a program too, and this is no command.
#[test]
fn a_sentence_that_begins_like_a_command_gets_to_it() {
    let mut s = at_home();
    s.write(".all-is-real", "");
    s.say("use the cloud");
    for line in ["split 248.60 between 5 people", "sort out my desktop"] {
        s.cloud.got.lock().unwrap().clear();
        assert_eq!(s.say(line).text, "cloudy", "{line}");
        assert!(s.cloud.got.lock().unwrap()[0].ends_with(line), "{line}");
    }
}

/// A line is an order only when all of its words belong to it.
#[test]
fn an_order_counts_only_as_a_whole() {
    let s = at_home();
    for line in ["mute the sound", "start a timer for 10 minutes", "undo"] {
        assert!(s.assistant.knows_the_order(line), "{line}");
    }
    for line in [
        "painting shouldn't mute anything anymore",
        "nobody here should ever restart the computer on a sunday",
    ] {
        assert!(!s.assistant.knows_the_order(line), "{line}");
    }
}

// END OF FILE
