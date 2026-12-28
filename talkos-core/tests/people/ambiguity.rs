//! Whether he asks when he should, and only then.
//!
//! `ambiguity.tsv` has a line for each case, with what is right and why. There
//! are two ways to get one wrong, and they are counted apart: he assumed too
//! much, or he asked too much. Fixing one must not be paid for with the other.
//!
//! And three people sit down for two weeks. One always says yes, one often has
//! to put him right, and one is in between. Afterwards he asks each of them as
//! much as they need.

use super::*;

const CASES: &str = include_str!("ambiguity.tsv");

/// Loose sentences about settings, for whoever says yes to them.
const LOOSE: &[(&str, &str)] = &[
    ("easy on my peepers", "turn on night light"),
    ("i want some peace", "turn on do not disturb"),
    ("its way too bright for this hour", "make everything dark"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Came {
    Does,
    Says,
    Asks,
    Always,
}

fn a_day(s: &mut Setup, said: &str, reads: &str) -> (Came, Reply) {
    s.reads(&[&format!("do: {reads}")]);
    // To look how a setting is now does nothing yet.
    let did = |s: &Setup| {
        let all = s.pretended().into_iter();
        all.filter(|c| !c.starts_with("gsettings get")).count()
    };
    let from = did(s);
    let reply = s.say(said);
    let own_question = reply.by_key || reply.text.starts_with("I don't know that one yet");
    let came = if own_question {
        assert_eq!(did(s), from, "{said}: done before the yes");
        Came::Asks
    } else if reply.asks {
        Came::Always
    } else if reply.text.contains("I took that as") {
        Came::Says
    } else {
        assert!(!reply.missed, "{said}: {reply:?}");
        Came::Does
    };
    (came, reply)
}

fn what_came_before(s: &mut Setup, before: &str, said: &str, reads: &str) {
    let yeses = match before {
        "-" => 0,
        "yes to it" | "no to it" | "passed over" => {
            a_day(s, said, reads);
            s.say(match before {
                "yes to it" => "yes",
                "no to it" => "no",
                _ => "what time is it",
            });
            if reads == "shut down" {
                return;
            }
            // Somebody else's evening: back to how it was.
            s.assistant.goes_by(Way::Rules);
            s.say("undo that");
            s.say("what time is it");
            s.assistant.goes_by(Way::Model);
            0
        }
        "two yeses" => 2,
        "three yeses" | "then wrong" => 3,
        other => panic!("{other}"),
    };
    for (said, reads) in &LOOSE[..yeses] {
        let (came, _) = a_day(s, said, reads);
        assert_eq!(came, Came::Asks, "{said}");
        s.say("yes");
        s.say("what time is it");
    }
    if before == "then wrong" {
        let (came, reply) = a_day(s, "cant see a thing", "make the screen brighter");
        assert_eq!(came, Came::Says, "{reply:?}");
        s.say("not what I meant");
        s.say("never mind");
    }
}

#[test]
fn he_asks_when_he_should_and_only_then() {
    std::env::remove_var("REAL_MODEL");
    let (mut all, mut assumed, mut asked) = (0, 0, 0);
    let mut wrong = Vec::new();
    for line in CASES.lines().filter(|line| !line.starts_with('#')) {
        let cells: Vec<_> = line.split('\t').collect();
        let [before, said, reads, right, why] = cells[..] else {
            panic!("{line}");
        };
        let mut s = at_a_desk();
        s.assistant.goes_by(Way::Model);
        what_came_before(&mut s, before, said, reads);
        let (came, reply) = a_day(&mut s, said, reads);
        let right = match right {
            "does" => Came::Does,
            "says" => Came::Says,
            "asks" => Came::Asks,
            "always" => Came::Always,
            other => panic!("{other}"),
        };
        all += 1;
        if came == right {
            continue;
        }
        let asks = |came: Came| matches!(came, Came::Asks | Came::Always);
        let kind = match (asks(right), asks(came)) {
            (true, false) => {
                assumed += 1;
                "assumed too much"
            }
            (false, true) => {
                asked += 1;
                "asked too much"
            }
            _ => "said it another way",
        };
        wrong.push(format!(
            "{kind}: {before} | {said}: {came:?}, not {right:?} ({why})\n    {}",
            reply.text
        ));
    }
    println!("{all} cases, assumed too much {assumed}, asked too much {asked}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// He says why, and it is what decided it.
#[test]
fn why_he_asked_is_what_decided_it() {
    let mut s = at_a_desk();
    s.assistant.goes_by(Way::Model);
    let (_, _) = a_day(&mut s, "get me online", "open the browser");
    let waits = s.say("why?").text;
    s.reads(&["look: why did you do that"]);
    let why = s.say("why did you ask me that?").text;
    assert_eq!(waits, why);
    assert!(why.contains("hadn't heard them from you before"), "{why}");
    assert_eq!(s.say("yes").text, "Opening Firefox.");
    let (_, _) = a_day(&mut s, "get me online", "open the browser");
    s.reads(&["look: why did you do that"]);
    let why = s.say("why didn't you ask me?").text;
    assert!(why.contains("You taught me"), "{why}");
}

/// What the three of them say, all of it about settings, and what it means.
const TWO_WEEKS: &[(&str, &str)] = &[
    ("easy on my peepers", "turn on night light"),
    ("i want some peace", "turn on do not disturb"),
    ("its way too bright for this hour", "make everything dark"),
    ("cant hear a thing", "volume up"),
    ("the neighbours are complaining", "volume down"),
    ("shh", "mute"),
    ("these letters are ants", "make the text bigger"),
    ("i can take calls now", "turn off do not disturb"),
    ("good morning sunshine", "make everything light"),
    ("the glare is gone", "turn off night light"),
    ("give me my ears back", "unmute"),
    ("im half blind today", "make the text bigger"),
    ("the baby sleeps", "mute"),
    ("the baby is awake", "unmute"),
    ("party time", "volume up"),
    ("party is over", "volume down"),
    ("witching hour", "make everything dark"),
    ("back from the witching hour", "make everything light"),
    ("nobody bother me", "turn on do not disturb"),
    ("the world may come in", "turn off do not disturb"),
    ("candle light please", "turn on night light"),
    ("no more candles", "turn off night light"),
    ("grandpa is on the phone", "volume down"),
    ("grandpa hung up", "volume up"),
];

/// How many of the loose sentences of each week he asked about, for somebody
/// who has to put every `nth` guess right.
fn two_weeks(nth: Option<usize>) -> [usize; 2] {
    let mut s = at_a_desk();
    s.assistant.goes_by(Way::Model);
    let mut asked = [0, 0];
    for (at, (said, reads)) in TWO_WEEKS.iter().enumerate() {
        let (came, reply) = a_day(&mut s, said, reads);
        assert_ne!(came, Came::Does, "{said}: {reply:?}");
        asked[at * 2 / TWO_WEEKS.len()] += usize::from(came == Came::Asks);
        let wrong = nth.is_some_and(|nth| at % nth == nth - 1);
        match (came, wrong) {
            (Came::Asks, true) => drop(s.say("no")),
            (Came::Asks, false) => drop(s.say("yes")),
            (_, true) => drop(s.say("not what I meant")),
            _ => {}
        }
        if wrong {
            s.say("never mind");
        }
        s.say("what time is it");
    }
    asked
}

#[test]
fn he_asks_each_of_them_as_much_as_they_need() {
    let half = TWO_WEEKS.len() / 2;
    let never_wrong = two_weeks(None);
    let sometimes = two_weeks(Some(6));
    let often = two_weeks(Some(2));
    for (who, [first, second]) in [
        ("always says yes", never_wrong),
        ("in between", sometimes),
        ("often puts him right", often),
    ] {
        println!("{who}: {first} questions in week one, {second} in week two, of {half} each");
    }
    assert_eq!(never_wrong, [3, 0]);
    assert!(sometimes[1] > never_wrong[1] && sometimes[1] < often[1]);
    assert_eq!(often[1], half);
}
