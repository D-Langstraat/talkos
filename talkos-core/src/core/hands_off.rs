//! A question gets an answer, and while it does, nothing is opened or changed.
//!
//! Whatever reads the words may take "how many desktops are there?" for the
//! Desktop folder: a rule, a likeness in meaning, a model here or in the cloud.
//! So this doesn't hang on any of them being right. It stands where things
//! really happen, at the commands, the start of a program and the files that
//! keep a setting, and there it says no for as long as a question is answered.
//! Whoever asked then gets the answer from what is so right now.

use std::cell::Cell;

thread_local! {
    static OFF: Cell<bool> = const { Cell::new(false) };
    static REACHED: Cell<bool> = const { Cell::new(false) };
}

/// What `answer` says, and whether it reached for something on the way.
pub fn while_asked<T>(only_asked: bool, answer: impl FnOnce() -> T) -> (T, bool) {
    struct Before(bool, bool);
    impl Drop for Before {
        fn drop(&mut self) {
            OFF.set(self.0);
            REACHED.set(self.1);
        }
    }
    let _before = Before(OFF.replace(only_asked), REACHED.replace(false));
    let said = answer();
    (said, only_asked && REACHED.get())
}

pub fn are_off() -> bool {
    OFF.get()
}

/// Asked right before something would be opened or changed. `true` means that
/// it has to stay as it is.
pub fn stay_off() -> bool {
    if OFF.get() {
        REACHED.set(true);
    }
    OFF.get()
}

/// Words in front of a question that aren't part of it.
const BEFORE: &[&str] = &[
    "hey", "hi", "hello", "ok", "okay", "so", "and", "but", "well", "um", "uh", "oh", "now",
    "then", "also", "please", "actually", "just", "quick", "question", "alright", "wait",
];

/// Said before a question that is wrapped in a wish to hear the answer.
const TO_HEAR: &[&str] = &[
    "tell me",
    "can you tell me",
    "could you tell me",
    "will you tell me",
    "would you tell me",
    "can you say",
    "could you say",
    "can you see",
    "could you see",
    "can you check",
    "could you check",
    "check",
    "say",
    "remind me",
    "let me know",
    "do you know",
    "do you happen to know",
    "do you remember",
    "do you see",
    "i wonder",
    "i am wondering",
    "i was wondering",
    "i'm wondering",
    "i want to know",
    "i'd like to know",
    "i would like to know",
    "i need to know",
    "can i know",
    "may i know",
    "can i see",
    "can you find out",
    "could you find out",
    "find out",
    "would you know",
    "mind telling me",
    "i'm not sure",
    "i am not sure",
    "not sure",
    "i can't tell",
    "i can't see",
    "i'm curious",
    "curious",
    "any idea",
    "any clue",
    "no idea",
    "i forgot",
    "i don't know",
];

const WHAT: &[&str] = &[
    "what", "which", "who", "whose", "whom", "where", "how", "why", "when", "if", "whether",
];

const IS: &[&str] = &[
    "is", "are", "am", "was", "were", "do", "does", "did", "has", "have", "had", "will", "would",
    "can", "could", "should",
];

/// "On which desktop am I?"
const LEADS: &[&str] = &[
    "on", "in", "at", "to", "from", "for", "with", "of", "by", "since", "until", "till", "under",
];

/// How a thing can be: "Bluetooth on?", "still connected?"
const STATES: &[&str] = &[
    "on",
    "off",
    "open",
    "closed",
    "running",
    "going",
    "playing",
    "connected",
    "muted",
    "locked",
    "full",
    "empty",
    "installed",
    "hidden",
    "there",
    "here",
    "active",
    "enabled",
    "disabled",
    "done",
    "ready",
    "left",
    "set",
];

/// Whether this only asks something. "Can you open it?" and "why don't you turn
/// it on?" have the look of a question and are wishes.
pub fn only_asks(text: &str) -> bool {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    if low.contains('\n') || low.len() > 300 {
        return false;
    }
    // "Is it on? Then turn it off." asks for more than an answer.
    let mut any = false;
    for one in low.split_inclusive(['?', '!', ';', '.']) {
        // The dot in "budget.txt" ends nothing, and neither does one of these.
        let words: Vec<&str> = one
            .split(|c: char| c.is_whitespace() || c == ',')
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|w| !w.is_empty())
            .collect();
        if words.is_empty() || any && words.len() < 2 {
            continue;
        }
        if !asks(&words, one.contains('?')) {
            // What follows a dot inside of a name.
            let goes_on = any && !one.starts_with(' ');
            if !goes_on {
                return false;
            }
        }
        any = true;
    }
    any
}

fn asks(words: &[&str], marked: bool) -> bool {
    let mut words = words;
    let him = |w: &str| BEFORE.contains(&w) || w == "paco" || w == "talkos";
    while words.len() > 1 && him(words[0]) {
        words = &words[1..];
    }
    let said = words.join(" ");
    let wrapped = TO_HEAR
        .iter()
        .filter_map(|start| said.strip_prefix(start)?.strip_prefix(' '))
        .max_by_key(|rest| std::cmp::Reverse(rest.len()));
    if let Some(rest) = wrapped {
        let rest: Vec<&str> = rest.split(' ').collect();
        // "If you could open it" is as polite as it gets.
        let a_wish = ["if", "whether"].contains(&rest[0])
            && rest.get(1) == Some(&"you")
            && rest
                .get(2)
                .is_some_and(|w| ["can", "could", "would", "will", "might"].contains(w));
        return WHAT.contains(&rest[0]) && !a_wish && !for_how(&rest);
    }
    let [first, rest @ ..] = words else {
        return false;
    };
    if LEADS.contains(first) && rest.first().is_some_and(|w| WHAT[..8].contains(w)) {
        return asks(rest, marked);
    }
    if marked && told_as_a_question(words) {
        return true;
    }
    let whole = first;
    let first = first
        .trim_end_matches("'s")
        .trim_end_matches("'re")
        .trim_end_matches("n't");
    let first = match *whole {
        "whats" => "what",
        "wheres" => "where",
        "whos" => "who",
        "hows" => "how",
        "isnt" => "is",
        "arent" => "are",
        "doesnt" => "does",
        "didnt" => "did",
        _ => first,
    };
    let next = rest.first().copied().unwrap_or_default();
    let someone = ["i", "you", "we", "they", "it"].contains(&next);
    match first {
        // A name that ends in a mark: "Firefox?"
        _ if rest.is_empty() => WHAT[..8].contains(&first),
        "how" | "what" if ["about", "if"].contains(&next) => false,
        "why" if ["don't", "dont", "not"].contains(&next) => false,
        // "What I want is a bigger clock"
        "what" | "which" | "where" | "who" | "why" | "how" if someone && *whole == first => false,
        "what" | "which" | "who" | "whose" | "whom" | "why" => true,
        "where" | "how" => !for_how(words),
        "when" => *whole != "when" || IS.contains(&next),
        "is" | "are" | "was" => {
            let said = rest.join(" ");
            ![
                "it possible",
                "it ok",
                "it okay",
                "it alright",
                "there a way",
                "there any way",
                "there any chance",
                "there a chance",
                "you able",
            ]
            .iter()
            .any(|start| said.starts_with(start))
        }
        "am" | "were" | "does" | "did" | "has" => true,
        // "Do the dishes" and "have it open at eight" are none.
        "do" => {
            ["i", "you", "we", "they", "these", "those", "any"].contains(&next)
                && rest.get(1) != Some(&"mind")
                && !rest.join(" ").contains("you think you c")
        }
        "have" | "had" => ["i", "you", "we", "they"].contains(&next),
        "will" => next != "you",
        "should" => true,
        "would" => ["it", "this", "that", "there"].contains(&next) && marked,
        "any" | "anything" | "anyone" | "anybody" | "still" | "got" => marked,
        "can" | "could" => next == "it" && rest.get(1) == Some(&"be"),
        _ => false,
    }
}

/// "The sound is off?", "it's locked, right?", "Bluetooth on?": told, with a
/// mark behind it. "Turn it on?" and "Firefox?" are none of these.
fn told_as_a_question(words: &[&str]) -> bool {
    let (first, last) = (words[0], words[words.len() - 1]);
    let orders = [
        "turn", "switch", "put", "set", "keep", "leave", "make", "get", "have", "let", "go",
        "take", "move", "bring", "want", "show", "open", "close", "how", "can", "could", "would",
        "will", "why", "do", "start", "stop", "remind", "wake", "tell", "call", "ask", "and", "if",
        "when",
    ];
    if orders.contains(&first) || words.len() < 2 {
        return false;
    }
    let is = |w: &str| {
        [
            "is", "are", "was", "were", "isn't", "aren't", "has", "does", "did",
        ]
        .contains(&w)
            || w.ends_with("'s") && w != "let's"
    };
    // "Is there a way to" has its own look below.
    let told = !is(first) && words[1..words.len() - 1].iter().take(3).any(|w| is(w));
    let checked = ["right", "correct", "yes", "no", "huh"].contains(&last)
        || words[words.len() - 2].ends_with("n't") && ["it", "there", "they"].contains(&last);
    told || checked && words.len() > 2 || words.len() < 5 && STATES.contains(&last)
}

/// "How do I change it", "where can I set it": wants the way there, and that
/// has an answer of its own.
fn for_how(words: &[&str]) -> bool {
    let [first, next, who, ..] = words else {
        return false;
    };
    // "How do I know whether it is on" wants to know whether it is on.
    let knows = ["know", "tell", "see", "check", "find"];
    if words.get(3).is_some_and(|w| knows.contains(w))
        && words[4..].iter().any(|w| WHAT.contains(w))
    {
        return false;
    }
    let way = ["how", "where"].contains(first)
        && ["do", "can", "could", "would", "should", "may"].contains(next)
        && ["i", "we", "you", "one"].contains(who);
    // "Where are the settings for my printer" wants to be there.
    let page = *first == "where" && words.iter().any(|w| ["settings", "setting"].contains(w));
    way || page || *first == "how" && *next == "to"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_told_from_a_wish() {
        for asked in [
            "how many desktops are there?",
            "How many windows do I have open",
            "hey Paco, which screen is this?",
            "Where's the dock?",
            "is the wifi on",
            "are any timers going?",
            "any timers going?",
            "Can you tell me which app is in front?",
            "tell me how many drives there are",
            "do you know if bluetooth is on?",
            "do I have a second screen",
            "did you open that?",
            "what's in budget.txt?",
            "Is notes.txt on my desktop?",
            "ok so what is running",
            "When does the screen turn off?",
            "On which desktop am I?",
            "the sound is off?",
            "It's locked, right?",
            "Bluetooth on?",
            "still connected?",
            "anything playing?",
            "how do I know if the firewall is on?",
            "I'm not sure whether the timer is still going",
            "there's a second drive, isn't there?",
            "will the alarm ring tomorrow",
            "should the light be green",
        ] {
            assert!(only_asks(asked), "{asked}");
        }
        for wish in [
            "open the desktop",
            "can you open the downloads folder?",
            "could you turn it off?",
            "why don't you turn on dark mode?",
            "how about dark mode?",
            "what about a bigger clock?",
            "what if the bar was blue?",
            "do the dishes",
            "do a backup",
            "have firefox open at eight",
            "tell me a joke",
            "what I want is a bigger clock",
            "when it gets dark, turn on night light",
            "is it on? then turn it off",
            "is there a way to make it green?",
            "do you mind turning it off?",
            "will you empty the trash please?",
            "how do I change the wallpaper?",
            "Firefox?",
            "where are the settings for my printer",
            "dark mode",
            "check my mail",
            "I was wondering if you could open my downloads folder",
            "turn it on?",
            "dark mode?",
            "how do I turn it on?",
            "can the bar be blue?",
            "put the clock there?",
            "want to put it back?",
        ] {
            assert!(!only_asks(wish), "{wish}");
        }
    }

    #[test]
    fn it_holds_only_for_as_long_as_it_is_asked() {
        assert!(!stay_off());
        let (inside, reached) = while_asked(true, || {
            let (order, _) = while_asked(false, stay_off);
            assert!(!order);
            stay_off()
        });
        assert!(inside && reached);
        assert!(!stay_off());
        let (_, reached) = while_asked(true, are_off);
        assert!(!reached);
    }
}
