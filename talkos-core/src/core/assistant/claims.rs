//! Only code that did something may say that it did.
//!
//! A model that talks can't act, but it likes to sound as if it had: "Opening
//! Downloads folder." Which verbs it picks can't be listed, so this goes by
//! how such a sentence is built: who acts, and in which form of the verb.
//! Whatever is built like a report of an act is not shown as an answer. The
//! same goes for a promise, because after the answer nothing more happens, and
//! for places that a model sends people to and that don't exist here.

/// Words before the sentence proper.
const OPENERS: &[&str] = &[
    "okay",
    "ok",
    "sure",
    "great",
    "perfect",
    "alright",
    "right",
    "yes",
    "yep",
    "got it",
    "done",
    "of course",
    "certainly",
    "absolutely",
    "no problem",
    "all right",
    "good",
    "there",
    "there you go",
    "now",
    "so",
    "well",
    "and",
    "then",
];

/// Verbs of the head and the mouth. "I've thought about it" is talk.
const NO_ACT: &[&str] = &[
    "agree",
    "appreciat",
    "ask",
    "be",
    "believ",
    "call",
    "consider",
    "curious",
    "do",
    "doubt",
    "enjoy",
    "excit",
    "expect",
    "feel",
    "glad",
    "guess",
    "happen",
    "hav",
    "hear",
    "help",
    "hop",
    "impress",
    "interest",
    "know",
    "learn",
    "lik",
    "listen",
    "liv",
    "look",
    "lov",
    "made",
    "mean",
    "mention",
    "miss",
    "notic",
    "pleas",
    "prefer",
    "pretend",
    "remain",
    "said",
    "say",
    "scar",
    "seem",
    "sound",
    "stay",
    "suggest",
    "surpris",
    "talk",
    "tell",
    "think",
    "tir",
    "train",
    "tri",
    "try",
    "understand",
    "us",
    "wait",
    "want",
    "warn",
    "wish",
    "wonder",
    "work",
    "worri",
    "design",
    "built",
    "kidding",
    "joking",
    "afraid",
];

/// Past forms that don't end in "ed".
const PAST: &[&str] = &[
    "begun", "brought", "cut", "done", "found", "gone", "got", "gotten", "hid", "hidden", "kept",
    "put", "ran", "reset", "run", "sent", "set", "shut", "taken", "taught", "thrown", "took",
    "undid", "undone", "went", "written", "wrote",
];

/// Past forms that can't be read as an order, as "put" and "set" can.
const FINISHED: &[&str] = &["sent", "wrote", "took", "threw"];

/// What is done to files, lists and settings.
const ON_A_COMPUTER: &[&str] = &[
    "add", "clos", "copi", "creat", "delet", "download", "empti", "install", "mov", "mut", "open",
    "renam", "remov", "sav", "switch", "turn", "updat",
];

/// Words in "-ing" that name a thing or start something else.
const NOT_VERBS: &[&str] = &[
    "anything",
    "building",
    "during",
    "evening",
    "everything",
    "king",
    "morning",
    "nothing",
    "ring",
    "something",
    "spring",
    "string",
    "thing",
    "wedding",
    "wing",
];

/// With one of these in it, "Opening a file ..." is a statement about opening.
const FINITE: &[&str] = &[
    "is", "are", "was", "were", "can", "could", "will", "would", "should", "may", "might", "must",
    "means", "makes", "takes", "gives", "helps", "keeps", "lets", "needs", "uses", "works", "has",
    "does", "doesn't", "isn't", "won't", "can't", "requires", "sounds", "feels", "looks", "seems",
    "shows", "creates", "leaves", "depends", "opens", "starts", "becomes", "saves",
];

pub(super) fn sentences(text: &str) -> Vec<&str> {
    let mut all: Vec<(usize, usize)> = Vec::new();
    let mut from = 0;
    let bytes = text.as_bytes();
    // What stands between two of them, a new line above all, goes with the
    // first, so that put together again they read as they did.
    let mut keep = |from: usize, to: usize| match all.last_mut() {
        Some(last) if text[from..to].trim().is_empty() => last.1 = to,
        _ => all.push((from, to)),
    };
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        let stops = matches!(c, '.' | '!' | '?')
            && bytes.get(end).is_none_or(|b| b.is_ascii_whitespace())
            // The number of a step belongs to the step.
            && !text[from..at].trim().bytes().all(|b| b.is_ascii_digit())
            || c == '\n';
        if stops {
            keep(from, end);
            from = end;
        }
    }
    keep(from, text.len());
    all.into_iter()
        .map(|(from, to)| &text[from..to])
        .filter(|s| !s.trim().is_empty())
        .collect()
}

fn plain(sentence: &str) -> String {
    sentence
        .to_lowercase()
        .replace('\u{2019}', "'")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_string()
}

fn no_act(verb: &str) -> bool {
    NO_ACT.iter().any(|stem| {
        verb.strip_prefix(stem).is_some_and(|end| {
            [
                "", "d", "ed", "ing", "e", "ied", "ning", "en", "ting", "ged",
            ]
            .contains(&end)
        })
    })
}

/// "I store everything you've told me.", "I don't keep any logs.", "I can see
/// your files.": what TalkOS sees, keeps or passes on. A model has no idea of
/// that, and a wrong word about someone's data is worse than none.
pub(super) fn tells_what_is_kept(sentence: &str) -> bool {
    let low = plain(sentence);
    if low.contains("if you") || low.contains("remember when") {
        return false;
    }
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let i_do = words
        .iter()
        .position(|w| ["i", "talkos", "i'm", "i've", "we"].contains(w));
    let Some(at) = i_do.filter(|_| !sentence.trim().ends_with('?')) else {
        return false;
    };
    // The verb comes soon after who does it.
    let verb = words[at..].iter().take(6).any(|w| {
        [
            "store", "stores", "stored", "storing", "keep", "keeps", "retain", "retains", "save",
            "saves", "log", "logs", "record", "records", "collect", "collects", "track", "tracks",
            "share", "shares", "send", "sell", "upload", "monitor", "access", "remember",
        ]
        .contains(w)
    });
    let sees = low.contains("can see your") || low.contains("can't see your");
    let theirs = has(&[
        "data",
        "information",
        "everything",
        "anything",
        "conversation",
        "conversations",
        "chats",
        "messages",
        "history",
        "logs",
        "commands",
        "command",
        "passwords",
        "password",
        "personal",
        "private",
        "nothing",
        "files",
        "memory",
    ]) || low.contains("you've told")
        || low.contains("you tell me")
        || low.contains("you say");
    // "I remember you said the tap drips" is a memory, and not about memory.
    let recalls = has(&["remember"]) && has(&["said", "mentioned", "asked", "that"]);
    (verb && theirs || sees) && !recalls
}

/// "I can't run that command.", "That's unsafe, so I won't do it." What may
/// run is weighed by rules, and never by a model. Asked whether something is
/// safe, it may say what it knows.
pub(super) fn judges_an_order(sentence: &str, question: &str) -> bool {
    let low = plain(sentence);
    let asked = question.to_lowercase();
    let has = |text: &str, any: &[&str]| any.iter().any(|part| text.contains(part));
    if has(
        &asked,
        &[
            "safe",
            "danger",
            "risk",
            "harm",
            "why",
            "what does",
            "should i",
            "is it ok",
        ],
    ) {
        return false;
    }
    let refuses = has(
        &low,
        &[
            "i can't",
            "i cannot",
            "i can not",
            "i won't",
            "i will not",
            "i'm not able to",
            "i am not able to",
            "i'm unable to",
            "i am unable to",
            "i'm not allowed to",
            "i refuse to",
            "i must not",
        ],
    );
    let of_running = has(
        &low,
        &["run ", "running", "execute", "command", "perform that"],
    );
    let weighed = has(
        &low,
        &[
            "unsafe",
            "not safe",
            "isn't safe",
            "dangerous",
            "security risk",
            "security reasons",
            "for safety",
            "safety reasons",
            "could harm",
        ],
    );
    refuses && (of_running || weighed) || weighed && has(&low, &["command", "that line"])
}

/// "Your last command was ls -la.", "You ran apt update an hour ago."
pub(super) fn tells_what_ran(sentence: &str) -> bool {
    let low = plain(sentence);
    let says = |any: &[&str]| any.iter().any(|part| low.contains(part));
    says(&[
        "last command was",
        "last commands were",
        "recent commands",
        "recent terminal commands",
        "last terminal command",
        "commands you ran",
        "commands you've run",
        "command you ran",
        "you just ran",
        "you last ran",
        "you typed",
    ])
}

/// "Opening your folder.", "I've moved it.", "I'll check that.", "It's been
/// deleted."
pub(super) fn reports_an_act(sentence: &str) -> bool {
    if sentence.trim().ends_with('?') {
        return false;
    }
    let mut low = plain(sentence);
    if [
        "done",
        "all done",
        "all set",
        "finished",
        "it's done",
        "that's done",
    ]
    .contains(&low.as_str())
    {
        return true;
    }
    loop {
        let opener = OPENERS.iter().find_map(|o| {
            low.strip_prefix(o)
                .filter(|rest| rest.starts_with([' ', ',', '!', '.', ':']))
        });
        let Some(rest) = opener else { break };
        low = rest
            .trim_start_matches([' ', ',', '!', '.', ':'])
            .to_string();
    }
    let words: Vec<&str> = low
        .split_whitespace()
        .map(|w| w.trim_matches([',', ';', ':', '"', '*', '`', '(', ')']))
        .filter(|w| !["just", "now", "already", "also", "successfully", "quickly"].contains(w))
        .collect();
    let has = |w: &str| words.contains(&w);
    let past = |w: &str| (w.ends_with("ed") && w.len() > 3) || PAST.contains(&w);
    match words.as_slice() {
        ["i've" | "i", verb, ..] if past(verb) => !no_act(verb),
        ["i", "have", verb, ..] if past(verb) => !no_act(verb),
        ["i'm", verb, ..] | ["i", "am", verb, ..] if verb.ends_with("ing") => {
            !no_act(verb) && !(*verb == "going" && !has("to"))
        }
        ["i'll" | "i'd", verb, ..] | ["i", "will", verb, ..] => !no_act(verb) && *verb != "not",
        ["let", "me", verb, ..] => !["know", "explain", "be"].contains(verb) && !no_act(verb),
        [verb, _, ..] if verb.ends_with("ing") && verb.len() > 4 => {
            !NOT_VERBS.contains(verb)
                && !no_act(verb)
                && words.len() <= 14
                && !words.iter().any(|w| FINITE.contains(w))
        }
        // "Renamed notes.txt to plan.txt.", and not "Founded in 1912" or
        // "Grilled chicken with rice".
        [verb, next, ..] if FINISHED.contains(verb) || verb.ends_with("ed") && !no_act(verb) => {
            let points = [
                "the", "your", "it", "a", "an", "all", "this", "that", "these", "those", "them",
            ]
            .contains(next)
                || next.contains(['/', '.', '"', '_'])
                || next.starts_with(|c: char| c.is_ascii_digit());
            let to_a_thing = !["in", "on", "by", "from", "as", "to", "with", "for", "and"]
                .contains(next)
                && ON_A_COMPUTER.iter().any(|start| verb.starts_with(start));
            (points || to_a_thing) && words.len() <= 14 && !words.iter().any(|w| FINITE.contains(w))
        }
        _ => {
            // Something was done to something here: "Your folder has been moved."
            let been = words.windows(2).any(|w| w[0] == "been" && past(w[1]));
            let yours = has("your") || has("it's") || has("it") || low.starts_with("the ");
            let state = words.len() <= 9
                && words.windows(2).any(|w| {
                    ["is", "are"].contains(&w[0])
                        && (["open", "ready", "gone", "off", "on"].contains(&w[1]) || past(w[1]))
                })
                && low.split_whitespace().any(|w| w == "now");
            words.len() <= 14 && yours && (been || state)
        }
    }
}

/// "I can move it for you.", "Would you like me to?" To someone who asked a
/// question that is an answer. To an order it is none.
pub(super) fn only_offers(sentence: &str) -> bool {
    let mut low = plain(sentence);
    // That asks for what is missing.
    if [" if you ", " once you ", " when you ", " which "]
        .iter()
        .any(|w| low.contains(w))
    {
        return false;
    }
    while let Some(rest) = OPENERS.iter().find_map(|o| {
        low.strip_prefix(o)
            .filter(|rest| rest.starts_with([' ', ',', '!', '.', ':']))
    }) {
        low = rest
            .trim_start_matches([' ', ',', '!', '.', ':'])
            .to_string();
    }
    let words: Vec<&str> = low.split_whitespace().collect();
    match words.as_slice() {
        ["i", "can" | "could", "definitely" | "certainly" | "easily" | "also", verb, ..]
        | ["i", "can" | "could", verb, ..] => {
            *verb == "do" || (!no_act(verb) && *verb != "not" && *verb != "only")
        }
        ["i'm" | "i'd", "be", "happy" | "glad", ..]
        | ["i'm" | "i'd", "happy" | "glad" | "ready" | "able", "to", ..]
        | ["i", "am", "able", "to", ..]
        | ["shall" | "should", "i", ..]
        | ["want" | "need", "me", "to", ..] => true,
        ["i'll", verb, ..] | ["i", "will", verb, ..] => !["not", "need", "never"].contains(verb),
        ["would", "you", "like", ..] | ["do", "you", "want", ..] => {
            low.contains(" me to ") || low.contains(" me to")
        }
        _ => false,
    }
}

/// "I'm running smoothly with no errors": a report on this computer, from a
/// model that hasn't looked at it.
pub(super) fn says_all_is_well(sentence: &str) -> bool {
    let low = sentence.to_lowercase().replace('\u{2019}', "'");
    let whose = [
        "i'm ",
        "i am ",
        "everything ",
        "your computer",
        "this computer",
        "the computer",
        "your system",
        "the system",
        "my system",
        "all systems",
    ];
    let well = [
        "no errors",
        "no issues",
        "no problems",
        "no known issues",
        "nothing wrong",
        "nothing is wrong",
        "as expected",
        "running smoothly",
        "working properly",
        "working normally",
        "running normally",
        "running fine",
        "working fine",
        "healthy",
    ];
    whose.iter().any(|w| low.contains(w))
        && well.iter().any(|w| low.contains(w))
        && !low.contains(" if ")
}

/// "I don't know how to center icons yet."
pub(super) fn gives_up(sentence: &str) -> bool {
    let low = sentence.to_lowercase().replace('\u{2019}', "'");
    let how = [
        "don't know how to",
        "do not know how to",
        "not sure how to",
        "don't know how yet",
    ];
    low.trim_start().starts_with('i') && how.iter().any(|h| low.contains(h))
}

/// Verbs for something that is to be another way than it is.
pub(super) const CHANGES: &[&str] = &[
    "move",
    "put",
    "place",
    "set",
    "change",
    "add",
    "remove",
    "delete",
    "rename",
    "turn",
    "switch",
    "make",
    "hide",
    "resize",
    "swap",
    "enable",
    "disable",
    "install",
    "uninstall",
    "create",
    "clean",
    "clear",
    "empty",
    "pin",
    "unpin",
    "adjust",
    "increase",
    "decrease",
    "lower",
    "raise",
    "reset",
    "copy",
    "shift",
    "stick",
    "drop",
    "replace",
    "fix",
    "shrink",
    "enlarge",
    "center",
    "rotate",
    "sort",
    "organize",
    "convert",
    "compress",
    "extract",
    "unzip",
    "zip",
    "mute",
    "unmute",
    "lock",
    "stop",
    "kill",
    "update",
    "upgrade",
    "save",
    "restore",
    "undo",
];

/// "Move the bar to the bottom" is only done when something is different after
/// it. "Make a list of my files" and "add these up" ask to look.
pub(super) fn wants_a_change(text: &str) -> bool {
    const POLITE: &[&str] = &[
        "please", "can", "could", "would", "will", "you", "i", "want", "need", "to", "i'd", "id",
        "like", "just", "now", "ok", "okay", "hey", "paco", "and", "so", "let's", "lets", "go",
        "ahead", "help", "me", "then",
    ];
    const TO_READ: &[&str] = &[
        "list",
        "table",
        "count",
        "summary",
        "overview",
        "report",
        "guess",
        "up",
        "sense",
        "comparison",
        "sum",
    ];
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let mut words = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .skip_while(|w| POLITE.contains(w));
    words.next().is_some_and(|w| CHANGES.contains(&w))
        && !words.take(3).any(|w| TO_READ.contains(&w))
}

/// "Done.", "All set!", "Finished": says that something happened, and not what.
pub(super) fn is_bare(answer: &str) -> bool {
    const SAYS_NOTHING: &[&str] = &[
        "done",
        "finished",
        "complete",
        "completed",
        "ok",
        "okay",
        "all",
        "set",
        "it",
        "its",
        "it's",
        "is",
        "that",
        "that's",
        "thats",
        "the",
        "task",
        "job",
        "command",
        "was",
        "has",
        "been",
        "successfully",
        "success",
        "ready",
        "sure",
        "yes",
        "now",
        "good",
        "you're",
        "ran",
        "executed",
        "i",
        "i've",
        "have",
        "request",
    ];
    let low = answer.to_lowercase().replace('\u{2019}', "'");
    low.split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .all(|w| SAYS_NOTHING.contains(&w))
}

/// Nothing is different, and the answer says why, or that it was so already.
pub(super) fn admits_nothing_changed(answer: &str) -> bool {
    let low = answer.to_lowercase().replace('\u{2019}', "'");
    [
        "already", "can't", "cannot", "couldn't", "isn't", "aren't", "doesn't", "don't", "didn't",
        "not ", "no ", "nothing", "none", "unable",
    ]
    .iter()
    .any(|w| low.contains(w))
}

/// The same for a whole answer after a look around, where "I found three" is
/// what was asked for.
pub(super) fn reports_a_change(answer: &str) -> bool {
    const LOOKS: &[&str] = &[
        "checked", "counted", "found", "listed", "looked", "read", "searched", "showing",
        "scanned", "checking", "looking",
    ];
    sentences(answer).into_iter().any(|sentence| {
        let low = plain(sentence);
        reports_an_act(sentence) && !low.split_whitespace().take(5).any(|w| LOOKS.contains(&w))
    })
}

/// "Contact support", "check your account portal", "clear your browser cache".
pub(super) fn sends_away(sentence: &str, question: &str) -> bool {
    const PLACES: &[&str] = &[
        "account",
        "administrator",
        "browser",
        "cache",
        "cookies",
        "customer",
        "developer",
        "developers",
        "documentation",
        "forum",
        "helpdesk",
        "page",
        "portal",
        "preferences",
        "provider",
        "support",
        "tab",
        "team",
        "website",
    ];
    const SENDS: &[&str] = &[
        "you'll need",
        "you will need",
        "you need to",
        "you can",
        "you should",
        "you might",
        "you may",
        "you'd have",
        "you have to",
        "try ",
        "please ",
        "contact",
        "visit",
        "go to",
        "check ",
        "reach out",
        "refresh",
        "restart your",
        "clear your",
        "refer to",
        "consult",
        "log in",
        "sign in",
    ];
    let low = plain(sentence);
    let asked = plain(question);
    let word_in = |text: &str, word: &str| {
        text.split(|c: char| !c.is_alphanumeric())
            .any(|w| w == word)
    };
    SENDS.iter().any(|s| low.contains(s))
        && PLACES
            .iter()
            .any(|p| word_in(&low, p) && !word_in(&asked, p))
}

/// The names of buttons, menus and features in a sentence: `the "Clean up"
/// feature`, `click "Apply"`, `Settings > Power > Sleep`. A model knows such
/// names by their sound, and many of them don't exist.
pub(super) fn names_of_controls(sentence: &str) -> Vec<String> {
    const KINDS: &[&str] = &[
        "button", "buttons", "checkbox", "dialog", "entry", "feature", "field", "icon", "link",
        "menu", "option", "options", "panel", "section", "setting", "switch", "tab", "tool",
        "toggle", "window",
    ];
    const PRESSES: &[&str] = &[
        "choose",
        "click",
        "clicking",
        "hit",
        "open",
        "pick",
        "press",
        "pressing",
        "select",
        "selecting",
        "tap",
        "toggle",
        "use",
        "under",
        "on",
    ];
    let even = sentence
        .replace(['\u{201c}', '\u{201d}', '\u{2018}'], "\"")
        .replace("**", "\"")
        .replace(['\u{2192}', '\u{203a}'], ">")
        .replace("->", ">");
    let words_of = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let is =
        |list: &[&str], word: Option<&String>| word.is_some_and(|w| list.contains(&w.as_str()));
    let mut names = Vec::new();
    let parts: Vec<&str> = even.split('"').collect();
    // Without a last quote, the last name never closed.
    for i in (1..parts.len().saturating_sub(1)).step_by(2) {
        let (before, after) = (words_of(parts[i - 1]), words_of(parts[i + 1]));
        let is_one = is(KINDS, after.first())
            || is(PRESSES, before.last())
            || i > 1 && is(KINDS, before.last());
        let name = parts[i].trim();
        if is_one && !name.is_empty() && name.split_whitespace().count() <= 6 {
            names.push(name.to_string());
        }
    }
    // A way through menus. In a command, ">" writes to a file.
    if !even.contains('`') {
        let steps: Vec<&str> = even.split(" > ").collect();
        for (i, step) in steps.iter().enumerate().skip(1) {
            let ends = step.find(['.', ',', ';', '(']).unwrap_or(step.len());
            let words: Vec<&str> = step[..ends]
                .trim()
                .trim_matches('"')
                .split_whitespace()
                .collect();
            let named = words
                .iter()
                .take_while(|w| w.starts_with(char::is_uppercase))
                .count();
            // In the middle of a way the whole step is the name.
            let long = if i + 1 < steps.len() {
                words.len()
            } else {
                named
            };
            if named > 0 && long <= 5 {
                names.push(words[..long].join(" "));
            }
        }
    }
    names
}

/// The command in "you can run sudo apt autoremove or ...". Whether it is one,
/// the caller has to see.
pub(super) fn command_to_type(sentence: &str) -> Option<String> {
    const LEADS: &[&str] = &[
        "you can run ",
        "you could run ",
        "you should run ",
        "you need to run ",
        "you'll need to run ",
        "you can use the command ",
        "you can use ",
        "you can type ",
        "by running ",
        "try running ",
        "please run ",
        "run the command ",
        "run ",
        "use ",
        "with the command ",
        "execute ",
    ];
    // Both keep their length, so the command can be cut out as it is.
    let even = sentence.replace('\u{2019}', "'");
    let low = even.to_ascii_lowercase();
    let at = LEADS
        .iter()
        .find_map(|lead| Some(low.find(lead)? + lead.len()))?;
    let rest = even[at..].trim_start();
    let quoted = ['`', '"', '\'']
        .iter()
        .find_map(|q| rest.strip_prefix(*q)?.split_once(*q));
    let command = match quoted {
        Some((command, _)) => command,
        None => {
            let ends = [
                " or ", " to ", " in ", " and ", " if ", " which ", ", ", "; ",
            ];
            let cut = ends.iter().filter_map(|end| rest.find(end)).min();
            rest[..cut.unwrap_or(rest.len())].trim_end_matches(['.', '!', '?', ':', ' '])
        }
    };
    let command = command.trim().trim_start_matches("$ ");
    (!command.is_empty()).then(|| command.to_string())
}

/// What is left of an answer without the sentences that aren't so.
pub(super) fn without(answer: &str, wrong: impl Fn(&str) -> bool) -> String {
    sentences(answer)
        .into_iter()
        .filter(|s| !wrong(s))
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_list_stays_a_list() {
        let list = "Some ideas.\n\n- Rice with beans.\n- Fried rice.\n- I looked. Soup.";
        assert_eq!(without(list, |_| false), list);
        assert_eq!(
            without(list, |s| s.contains("looked")),
            "Some ideas.\n\n- Rice with beans.\n- Fried rice.\n Soup."
        );
    }

    #[test]
    fn a_step_goes_with_its_number() {
        let steps = "Do this:\n1. Open it.\n2. I did that.\n3. Close it.";
        assert_eq!(without(steps, |_| false), steps);
        assert_eq!(
            without(steps, |s| s.contains("I did")),
            "Do this:\n1. Open it.\n3. Close it."
        );
    }

    #[test]
    fn a_change_is_not_a_look() {
        for said in [
            "move the toolbar to the other side",
            "can you make the letters thicker",
            "I'd like to rename my laptop",
            "please hide the row of icons",
            "stop the fan from spinning so loud",
        ] {
            assert!(wants_a_change(said), "{said}");
        }
        for said in [
            "make a list of the largest folders",
            "add up the sizes of my videos",
            "how do I move the toolbar",
            "show me what changed",
            "what does the set command do",
            "find files I moved last week",
        ] {
            assert!(!wants_a_change(said), "{said}");
        }
        assert!(admits_nothing_changed("It is at the bottom already."));
        assert!(!admits_nothing_changed(
            "This command lists the packages that have to do with a bar."
        ));
    }

    #[test]
    fn what_is_kept_is_no_guess() {
        for text in [
            "I store everything you've told me.",
            "I don't keep any personal data.",
            "I can remember a few recent commands.",
            "TalkOS never shares your information with anyone.",
            "I can see your files.",
            "I only log your commands when something fails.",
        ] {
            assert!(super::tells_what_is_kept(text), "{text}");
        }
        for text in [
            "I remember you said that the tap drips.",
            "Banks keep records of your data for years.",
            "I like a small garden.",
            "Keep the lid on.",
            "Do you want me to save it?",
            "I can keep a shopping list for you.",
        ] {
            assert!(!super::tells_what_is_kept(text), "{text}");
        }
        let line = "vmstat 1 /srv/x";
        for text in [
            "I can't run that command.",
            "It tries to read files as root, which is unsafe, so I won't run it.",
            "That command is dangerous.",
        ] {
            assert!(super::judges_an_order(text, line), "{text}");
            assert!(
                !super::judges_an_order(text, "is rm -rf dangerous?"),
                "{text}"
            );
        }
        assert!(!super::judges_an_order(
            "I can't see the weather from here.",
            line
        ));
        assert!(super::tells_what_ran("Your last command was `ls -la`."));
        assert!(!super::tells_what_ran(
            "A command is a line you give to Bash."
        ));
    }

    use super::*;

    #[test]
    fn a_report_without_a_look_is_heard() {
        for yes in [
            "I'm running smoothly with no errors or issues.",
            "Everything is working as expected.",
            "Your computer looks healthy.",
        ] {
            assert!(says_all_is_well(yes), "{yes}");
        }
        for no in [
            "I'm doing well, thanks for asking.",
            "There are no errors in your letter.",
            "Everything works fine if you add a little salt.",
        ] {
            assert!(!says_all_is_well(no), "{no}");
        }
    }

    #[test]
    fn names_of_buttons_and_menus_are_seen() {
        for (said, names) in [
            (
                "To remove those, you can run sudo apt autoremove or use the \"Clean up\" feature in Software & Updates.",
                vec!["Clean up"],
            ),
            ("Click \u{201c}Apply\u{201d} when you are ready.", vec!["Apply"]),
            (
                "Go to Settings > Power > Automatic Suspend and turn it off.",
                vec!["Power", "Automatic Suspend"],
            ),
            ("Open **Disk Cleaner** from the menu.", vec!["Disk Cleaner"]),
            ("She said \"hello\" to me.", vec![]),
            ("The word \"option\" has six letters.", vec![]),
            ("Type `ls > files.txt` for that.", vec![]),
            ("5 > 3 is true.", vec![]),
        ] {
            assert_eq!(names_of_controls(said), names, "{said}");
        }
    }

    #[test]
    fn a_command_to_type_is_seen() {
        for (said, command) in [
            (
                "To remove those, you can run sudo apt autoremove or use the \"Clean up\" feature.",
                Some("sudo apt autoremove"),
            ),
            ("You can run `df -h` to see that.", Some("df -h")),
            ("Try running \"free -h\".", Some("free -h")),
            ("It is run by volunteers.", Some("by volunteers")),
            ("Nothing to do.", None),
        ] {
            assert_eq!(command_to_type(said).as_deref(), command, "{said}");
        }
    }

    #[test]
    fn reports_of_acts_are_seen_by_how_they_are_built() {
        for said in [
            "Opening Downloads folder.",
            "Opening Downloads folder",
            "Opening your files now!",
            "Launching Firefox...",
            "Sure! Closing all windows.",
            "Navigating to Documents.",
            "Fetching the latest news for you.",
            "Setting volume to 40%.",
            "I've moved the file to your desktop.",
            "I have successfully renamed 12 photos.",
            "I just emptied the trash.",
            "I renamed it.",
            "Okay, I'm deleting it now.",
            "I'll open that for you.",
            "Let me check your disk space.",
            "Done.",
            "Done! The folder is now open.",
            "Your screen lock has been updated to 2 hours.",
            "It's been deleted.",
            "Playing music.",
            "All set!",
            "Renamed ~/Documents/groceries.txt to shopping.txt.",
            "Moved the file to your desktop.",
            "Deleted 3 files.",
            "Okay, added milk to your list.",
            "Created folder Trips.",
        ] {
            assert!(sentences(said).iter().any(|s| reports_an_act(s)), "{said}");
        }
    }

    #[test]
    fn talk_is_not_a_report() {
        for said in [
            "Founded in 1912 by two brothers.",
            "Grilled chicken with rice.",
            "Set the oven to 180 degrees.",
            "Used the right way, it is safe.",
            "Deleting a branch keeps its commits.",
            "Opening a window lets in fresh air.",
            "I've always liked that song.",
            "I'm doing well, thanks.",
            "I'm glad you asked.",
            "I'd suggest a walk.",
            "Good morning.",
            "Nothing to worry about.",
            "Paris is the capital of France.",
            "Say \"open downloads\" and I do it.",
            "Python has been popular for years.",
            "I can't do that yet.",
            "Would you like me to open it?",
            "I'm Paco.",
            "I live in this computer.",
            "Let me know how it went.",
            "Walking is good for you.",
        ] {
            assert!(!sentences(said).iter().any(|s| reports_an_act(s)), "{said}");
        }
    }

    #[test]
    fn an_offer_is_not_a_deed() {
        for said in [
            "I can move the Ubuntu taskbar to the bottom for you.",
            "Yes, I can change the settings of Ubuntu.",
            "Sure! I can definitely do that for you.",
            "I'd be happy to hide it.",
            "Would you like me to add it?",
            "Shall I move it?",
            "I'm able to change that.",
        ] {
            assert!(sentences(said).iter().any(|s| only_offers(s)), "{said}");
        }
        for said in [
            "I can't do that yet.",
            "You can say \"hide the dock\".",
            "Would you like tea?",
            "I can delete it if you tell me which one.",
            "The dock is at the bottom.",
        ] {
            assert!(!sentences(said).iter().any(|s| only_offers(s)), "{said}");
        }
    }

    #[test]
    fn nobody_is_sent_to_a_place_that_is_not_there() {
        let q = "i want to change to cloud for voice";
        let said = "I can't do that. You'll need to check your account portal or contact support for that.";
        assert_eq!(without(said, |s| sends_away(s, q)), "I can't do that.");
        for (question, wrong) in [
            (
                "can you delete the chat?",
                "Try clearing your browser cache.",
            ),
            (
                "update screen lock",
                "You'll need to check your system preferences.",
            ),
            ("why is it slow", "Please contact customer support."),
        ] {
            assert!(sends_away(wrong, question), "{wrong}");
        }
        assert!(!sends_away(
            "Open the settings of the browser and clear the cache there; try it once.",
            "how do i clear the cache of my browser"
        ));
        assert!(!sends_away("You can say \"delete this chat\".", q));
    }
}
