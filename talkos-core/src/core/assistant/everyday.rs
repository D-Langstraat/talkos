//! Small everyday things that need no model: the time somewhere else, days
//! until a date, converting units, lists, tidying a folder, getting a file
//! back from the trash.

use crate::t;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::{Datelike, Local, NaiveDate, NaiveTime, TimeZone, Weekday};

use super::as_background;
use super::engine::{Assistant, OnProgress, Session, MANY_FILES};
use super::one_color;
use super::reply::{Progress, Reply};
use super::room;
use super::said_at;
use super::updating;
use super::upkeep::{self, Upkeep};
use crate::core::desktop::apps::{self, Found};
use crate::core::exec::plan::{quote, Plan};
use crate::core::files::find::{self, Kind, Query};
use crate::core::paths;
use crate::core::settings::AiMode;
use crate::core::undo::{Place, Set};

#[derive(Debug, Clone, PartialEq)]
pub enum Everyday {
    /// The time in a city or country.
    TimeIn(String),
    /// Something that can be said right away.
    Say(String),
    /// Something to say, with buttons. Each is what it says and what it asks.
    Offer(&'static str, Vec<(&'static str, &'static str)>),
    DaysUntil(String),
    IsTheMicOn,
    WhereDoesMyDataGo,
    WhatIsInTheTrash,
    FromTheTrash(String),
    LastFile,
    /// Files changed from one day to another, both counted back from today,
    /// and what those days are called.
    WhatIDid(i64, i64, &'static str),
    BackUp(String),
    AddToList {
        list: String,
        items: Vec<String>,
        new: bool,
    },
    OffTheList {
        list: String,
        item: String,
    },
    ShowList(String),
    Tidy(String),
    Updates,
    Upkeep(Upkeep),
    /// "What's updating?", "can I shut down now?"
    Updating(updating::Ask),
    /// How many days back everything stays, if they said.
    MakeRoom(room::Keep),
    HowPrivate,
    /// Where the network is slow: the signal, the router or what is behind it.
    WhyIsItSlow,
    MostMemory,
    Uuid,
    MyName,
    /// Everything it takes to have a model on this computer.
    GetModel,
    RemoveModel,
    HowIsTheDownload,
    StopTheDownload,
    /// What runs without a question, because the user said so.
    WhatNeedsNoQuestion,
    AskAgain,
    HowMany(Kind, Option<String>),
    FilesWith {
        words: String,
        folder: String,
    },
    AppsHere,
    IsInstalled(String),
    WebSearch {
        words: String,
        google: bool,
    },
    Wallpaper(String),
    /// One color behind the windows: its name and how GNOME writes it.
    OneColor(one_color::Wish),
    /// Looked up with one harmless command, and how to say it.
    Name(&'static str, &'static str),
    /// "rename all the txt files in documents to md"
    NewEnding {
        from: String,
        to: String,
        folder: Option<String>,
    },
}

/// Another way to say something TalkOS already knows.
pub fn reword(text: &str) -> Option<String> {
    if let Some(known) = super::to_him::all_dark_or_light(text) {
        return Some(known.to_string());
    }
    let words = words(text);
    let said = words.join(" ");
    // "Give me a reminder in ten minutes to stretch."
    for start in [
        "give me", "set me", "set", "add", "make me", "make", "create", "i need", "i want",
    ] {
        let rest = said
            .strip_prefix(start)
            .and_then(|rest| rest.strip_prefix(" a reminder "));
        if let Some(rest) = rest {
            // Names keep their capitals.
            let low = text.to_lowercase();
            let own = low.find(" a reminder ").and_then(|at| text.get(at + 12..));
            return Some(format!("remind me {}", own.unwrap_or(rest)));
        }
    }
    // "This should open home" is said when it didn't.
    for start in ["this should ", "that should ", "it should ", "you should "] {
        let rest = said.strip_prefix(start);
        if let Some(rest) = rest.filter(|rest| rest.starts_with("open ")) {
            return Some(rest.to_string());
        }
    }
    // "Tell me what windows are open" asks what windows are open.
    for start in ["show me ", "tell me ", "can you tell me ", "do you know "] {
        let Some(rest) = said.strip_prefix(start) else {
            continue;
        };
        let asks = ["what", "what's", "which", "where", "when", "how", "who"];
        let first = rest.split(' ').next().unwrap_or_default();
        if asks.contains(&first) && super::understand::exactly(rest).is_some() {
            return Some(rest.to_string());
        }
    }
    let same = |all: &[&str]| all.contains(&said.as_str());
    let plain = |s: &str| Some(s.to_string());
    if same(&[
        "it's too bright",
        "its too bright",
        "too bright",
        "make the screen darker",
        "make it darker",
        "darker",
        "the screen is so bright",
        "make it less bright",
    ]) {
        return plain("dim the screen");
    }
    if same(&[
        "it's too dark",
        "its too dark",
        "too dark",
        "i can't see the screen",
    ]) {
        return plain("make the screen brighter");
    }
    if same(&["it's too loud", "its too loud", "too loud"]) {
        return plain("turn the volume down");
    }
    if same(&[
        "it's too quiet",
        "its too quiet",
        "too quiet",
        "i can't hear it",
        "i can't hear anything",
    ]) {
        return plain("turn the volume up");
    }
    if same(&[
        "go back to the normal desktop",
        "go back to normal",
        "go back to the usual desktop",
        "go back to ubuntu",
    ]) {
        return plain("normal desktop");
    }
    if same(&[
        "i want to see the commands you run",
        "i want to see the commands",
        "i want to see every command",
        "let me see the commands you run",
    ]) {
        return plain("always show the commands");
    }
    if same(&[
        "take me home",
        "go home",
        "bring me home",
        "home sweet home",
    ]) {
        return plain("open home");
    }
    if let Some(place) = after(
        &words,
        &[
            "take me back to",
            "take me to",
            "get me to",
            "bring me to",
            "bring me back to",
        ],
    ) {
        return (!place.is_empty()).then(|| format!("open {place}"));
    }
    if let Some(name) = after(&words, &["where'd", "where has", "where have", "where did"])
        .and_then(|rest| {
            let gone = [" gone to", " gone", " go to", " go", " went"];
            gone.iter()
                .find_map(|end| rest.strip_suffix(end).map(str::to_string))
        })
    {
        return Some(format!("where did {name} go"));
    }
    if same(&[
        "how full is my disk",
        "how full is the disk",
        "how full is my drive",
        "how full is my computer",
        "how much room do i have left",
        "how much room is left",
        "how much room do i have",
        "how much space do i have left",
        "am i running out of space",
        "am i out of space",
    ]) {
        return plain("how much disk space is left");
    }
    if same(&["empty the trash", "empty my trash", "empty the bin"]) {
        return plain("$ gio trash --empty");
    }
    if let Some(rest) = after(
        &words,
        &["set a timer for", "timer for", "start a timer for"],
    ) {
        return Some(format!("remind me in {rest} that your timer is up"));
    }
    if let Some(rest) = after(&words, &["set a timer", "start a timer"]) {
        return rest
            .is_empty()
            .then(|| "remind me that your timer is up".to_string());
    }
    if let Some(rest) = after(
        &words,
        &["wake me up", "wake me", "set an alarm for", "set an alarm"],
    ) {
        let rest = rest.trim_start_matches("at ");
        let (time, day) = rest.split_once(' ').unwrap_or((rest, ""));
        let hour = time.chars().all(|c| c.is_ascii_digit() || c == ':') && !time.is_empty();
        // Nobody asks to be woken in the evening without saying so.
        let half = if hour && !["am", "pm"].contains(&day.split(' ').next().unwrap_or("")) {
            "am"
        } else {
            ""
        };
        return Some(format!("remind me at {time}{half} {day} to wake up").replace("  ", " "));
    }
    None
}

/// "How private are you?", "what are your privacy settings". Ubuntu has a page
/// with that name too, and opening it is another ask.
fn asks_how_private(said: &str) -> bool {
    let words: Vec<&str> = said.split(' ').collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let about_him = has(&["you", "your", "talkos", "paco", "this", "set"]);
    has(&["private", "privacy"])
        && about_him
        && words.len() <= 9
        && has(&[
            "how", "what", "what's", "whats", "which", "show", "are", "is",
        ])
        && !has(&[
            "chat", "window", "tab", "browser", "open", "policy", "mean", "mode",
        ])
}

pub fn understand(text: &str) -> Option<Everyday> {
    let words = words(text);
    let said = words.join(" ");
    let same = |all: &[&str]| all.contains(&said.as_str());
    if let Some(ask) = updating::understand(text) {
        return Some(Everyday::Updating(ask));
    }
    if let Some(ask) = upkeep::understand(&said) {
        return Some(Everyday::Upkeep(ask));
    }
    if asks_how_private(&said) {
        return Some(Everyday::HowPrivate);
    }
    if let Some(keep) = room::understand(&said) {
        return Some(Everyday::MakeRoom(keep));
    }
    if same(&[
        "are you listening",
        "are you listening to me",
        "can you hear me",
        "is the mic on",
        "is the microphone on",
        "is my microphone on",
        "are you spying on me",
    ]) {
        return Some(Everyday::IsTheMicOn);
    }
    if same(&[
        "do you send my data anywhere",
        "where does my data go",
        "do you share my data",
        "do you sell my data",
        "is my data private",
        "is this private",
        "are you private",
        "who can see what i say",
        "do you use the cloud",
        "are you using the cloud",
    ]) {
        return Some(Everyday::WhereDoesMyDataGo);
    }
    if same(&[
        "my eyes hurt",
        "my eyes are tired",
        "i can't read this",
        "i can't read that",
        "i can't see this",
        "it's hard to read",
        "it's too small to read",
        "this is too small",
        "everything is too small",
    ]) {
        return Some(Everyday::Offer(
            t!("everyday.lets_fix_that_what_would_help"),
            vec![
                (t!("everyday.bigger_text"), "make the text bigger"),
                (t!("everyday.bigger_everything"), "make the screen bigger"),
                (t!("everyday.dimmer_screen"), "dim the screen"),
                (t!("everyday.warmer_colors"), "turn on night light"),
            ],
        ));
    }
    if same(&[
        "make the screen dark",
        "make my screen dark",
        "kill the lights",
        "lights out",
        "turn off the lights",
    ]) {
        return Some(Everyday::Offer(
            t!("everyday.dark_in_which_way"),
            vec![
                (t!("everyday.dark_colors"), "make everything dark"),
                (t!("everyday.dimmer_screen"), "dim the screen"),
                (t!("everyday.screen_off_and_locked"), "lock the screen"),
            ],
        ));
    }
    if same(&[
        "turn yourself off",
        "turn off talkos",
        "switch yourself off",
        "stop talkos",
        "go away",
    ]) {
        return Some(Everyday::Offer(
            t!("everyday.esc_closes_this_window_and_i"),
            vec![("Stop", "$ systemctl --user stop talkosd")],
        ));
    }
    if same(&[
        "my printer doesn't work",
        "my printer isn't working",
        "the printer doesn't work",
        "the printer isn't working",
        "i can't print",
    ]) {
        return Some(Everyday::Offer(
            t!("everyday.printers_lets_see_whether_this_computer"),
            vec![
                (t!("everyday.whats_waiting_to_print"), "$ lpstat -t"),
                (t!("everyday.printer_settings"), "open printers settings"),
            ],
        ));
    }
    if same(&[
        "delete old downloads",
        "delete my old downloads",
        "clean out my downloads",
        "get rid of old downloads",
        "clear out my downloads",
    ]) {
        return Some(Everyday::Offer(
            t!("everyday.how_old_is_old_they_go"),
            vec![
                (
                    t!("everyday.older_than_a_month"),
                    "delete files in my downloads older than 30 days",
                ),
                (
                    t!("everyday.older_than_a_year"),
                    "delete files in my downloads older than 365 days",
                ),
            ],
        ));
    }
    if same(&[
        "get back the file i deleted",
        "get my file back",
        "i deleted a file by accident",
        "i deleted something by accident",
        "i deleted the wrong file",
        "i accidentally deleted a file",
        "restore a deleted file",
        "what's in the trash",
        "what is in the trash",
        "what's in my trash",
        "show the trash",
        "show me the trash",
        "show my trash",
    ]) {
        return Some(Everyday::WhatIsInTheTrash);
    }
    if let Some(name) = after(&words, &["put back", "restore", "get back", "bring back"])
        .and_then(|rest| Some(rest.strip_suffix(" from the trash")?.to_string()))
    {
        return Some(Everyday::FromTheTrash(name));
    }
    if same(&[
        "open the last file i worked on",
        "open the file i was working on",
        "open my last file",
        "open the last thing i worked on",
        "open what i was working on",
        "open my latest file",
        "open the newest file",
    ]) {
        return Some(Everyday::LastFile);
    }
    if same(&[
        "is there an update",
        "are there updates",
        "are there any updates",
        "is there anything to update",
        "is my computer up to date",
        "am i up to date",
        "check for updates",
    ]) {
        return Some(Everyday::Updates);
    }
    let today = Local::now().date_naive();
    if let Some(answer) = chance(&words).or_else(|| calendar_fact(&said, today)) {
        return Some(Everyday::Say(answer));
    }
    if let Some(answer) = small_talk(&said) {
        return Some(Everyday::Say(answer.to_string()));
    }
    if let Some(days) = what_i_did(&said, today) {
        return Some(days);
    }
    if let Some(folder) = back_up(&words) {
        return Some(Everyday::BackUp(folder));
    }
    if same(&[
        "what's my name",
        "what is my name",
        "do you know my name",
        "do you know who i am",
        "who am i",
        "say my name",
    ]) {
        return Some(Everyday::MyName);
    }
    if same(&[
        "get a model",
        "get your model",
        "get the model",
        "install a model",
        "install the model",
        "install your model",
        "download a model",
        "set up a model",
        "set up your model",
        "set up the model",
        "get a language model",
        "install a language model",
        "why isn't your model running",
        "is your model running",
        "get ollama",
        "install ollama",
        "set up ollama",
        "download ollama",
        "go on with the download",
        "resume the download",
    ]) {
        return Some(Everyday::GetModel);
    }
    if same(&[
        "remove your model",
        "remove the model",
        "remove ollama",
        "uninstall your model",
        "uninstall the model",
        "uninstall ollama",
        "delete your model",
        "delete the model",
    ]) {
        return Some(Everyday::RemoveModel);
    }
    if same(&[
        "how is the download",
        "how's the download",
        "how is the download going",
        "how's the download going",
        "how far is the download",
        "how far is it",
        "is the model here yet",
        "is your model ready",
        "is the model ready",
    ]) {
        return Some(Everyday::HowIsTheDownload);
    }
    if same(&[
        "stop the download",
        "stop downloading",
        "cancel the download",
        "pause the download",
    ]) {
        return Some(Everyday::StopTheDownload);
    }
    if same(&[
        "what do you run without asking",
        "what don't you ask about",
        "what did i always allow",
        "what do i always allow",
    ]) {
        return Some(Everyday::WhatNeedsNoQuestion);
    }
    if same(&["ask me again", "ask again", "start asking again"]) {
        return Some(Everyday::AskAgain);
    }
    if let Some(ask) = files_with(&words) {
        return Some(ask);
    }
    if let Some(ask) = how_many(&words) {
        return Some(ask);
    }
    if slow_network_asked(&said) {
        return Some(Everyday::WhyIsItSlow);
    }
    if [
        "using the most memory",
        "uses the most memory",
        "using most of my memory",
    ]
    .iter()
    .chain(&[
        "using the most ram",
        "uses the most ram",
        "eating my memory",
    ])
    .chain(&[
        "eating all my memory",
        "using all my memory",
        "using all my ram",
    ])
    .any(|end| said.ends_with(end))
        && !said.starts_with("how")
    {
        return Some(Everyday::MostMemory);
    }
    if same(&[
        "uuid",
        "make a uuid",
        "generate a uuid",
        "new uuid",
        "make a unique id",
        "generate a unique id",
    ]) {
        return Some(Everyday::Uuid);
    }
    if same(&[
        "what's my username",
        "what is my username",
        "what's my user name",
        "who am i logged in as",
    ]) {
        return Some(Everyday::Name(t!("everyday.youre_signed_in_as"), "id -un"));
    }
    if same(&[
        "what's my computer's name",
        "what is my computer's name",
        "what's this computer called",
        "what's my computer called",
        "what's the name of this computer",
        "what's my hostname",
    ]) {
        return Some(Everyday::Name(
            t!("everyday.this_computer_is_called"),
            "uname -n",
        ));
    }
    if same(&[
        "what apps do i have",
        "what programs do i have",
        "which apps do i have",
        "show my apps",
        "show me my apps",
        "list my apps",
        "what's installed",
        "what apps are installed",
    ]) {
        return Some(Everyday::AppsHere);
    }
    if let Some(name) = after(&words, &["is", "do i have"])
        .and_then(|rest| rest.strip_suffix(" installed").map(str::to_string))
        .filter(|name| name.split(' ').count() <= 3)
    {
        return Some(Everyday::IsInstalled(name));
    }
    if let Some(search) = web_search(&words) {
        return Some(search);
    }
    if let Some(picture) = wallpaper(text, &said) {
        return Some(Everyday::Wallpaper(picture));
    }
    if let Some(wish) = one_color::understand(text) {
        return Some(Everyday::OneColor(wish));
    }
    if same(&[
        "what's on my calendar",
        "what is on my calendar",
        "do i have any meetings",
        "do i have any meetings today",
        "what's my schedule",
        "what's on my schedule",
        "show my calendar",
        "show me my calendar",
    ]) {
        return Some(Everyday::Offer(
            t!("everyday.i_cant_read_your_calendar_yet"),
            vec![
                (t!("everyday.open_it"), "open calendar"),
                (t!("everyday.whats_planned"), "what's planned"),
            ],
        ));
    }
    let writes_to = after(&words, &["call", "phone", "text", "message", "email"]);
    // "call me Sam" is a name, "text files" are files.
    if writes_to.is_some_and(|rest| {
        ["mom", "mum", "dad", "my ", "him", "her", "them"]
            .iter()
            .any(|who| rest.starts_with(who))
            || (rest.contains(" i'm ") || rest.contains(" that "))
    }) {
        return Some(Everyday::Say(
            t!("everyday.i_cant_call_or_write_to").to_string(),
        ));
    }
    if let Some(ask) = new_ending(&words) {
        return Some(ask);
    }
    if let Some(folder) = tidy(&words) {
        return Some(Everyday::Tidy(folder));
    }
    if let Some(place) = after(
        &words,
        &[
            "what time is it in",
            "what's the time in",
            "what is the time in",
            "time in",
            "what time is it over in",
        ],
    ) {
        return (1..=3)
            .contains(&place.split(' ').count())
            .then_some(Everyday::TimeIn(place));
    }
    if let Some(day) = after(
        &words,
        &[
            "how many days until",
            "how many days till",
            "how many days to",
            "how long until",
            "days until",
            "how many more days until",
        ],
    ) {
        return Some(Everyday::DaysUntil(day));
    }
    if let Some(answer) = convert(&words) {
        return Some(Everyday::Say(answer));
    }
    lists(text)
}

/// Small words that deserve an answer at once, model or not.
fn small_talk(said: &str) -> Option<&'static str> {
    Some(match said {
        "thank you" | "thanks" | "thank you so much" | "thanks a lot" | "thank you paco"
        | "thanks paco" => t!("everyday.anytime"),
        "good night" | "goodnight" | "good night paco" => {
            t!("everyday.good_night_ill_be_here_when")
        }
        "make me an admin" | "make me an administrator" => {
            t!("everyday.only_someone_who_is_an_administrator")
        }
        "bye" | "goodbye" | "see you" | "see you later" | "see you tomorrow" => {
            t!("everyday.see_you_ill_keep_your_place")
        }
        "i'm bored" | "im bored" => {
            t!("everyday.ask_me_something_youve_always_wondered")
        }
        _ => return None,
    })
}

/// A coin, a die, or a number between two others.
fn chance(words: &[String]) -> Option<String> {
    let one_of = |count: u64| {
        use std::hash::{BuildHasher, Hasher};
        // Random enough for a coin: every new state starts with new keys.
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
            % count
    };
    match words.join(" ").as_str() {
        "flip a coin" | "toss a coin" | "heads or tails" => {
            return Some(
                [t!("everyday.heads"), t!("everyday.tails")][one_of(2) as usize].to_string(),
            )
        }
        "roll a die" | "roll a dice" | "roll the dice" | "throw a die" => {
            return Some(format!("{}.", one_of(6) + 1))
        }
        _ => {}
    }
    let rest = after(
        words,
        &[
            "pick a number between",
            "pick a number from",
            "give me a number between",
        ],
    )?;
    let (low, high) = rest
        .split_once(" and ")
        .or_else(|| rest.split_once(" to "))?;
    let (low, high): (u64, u64) = (low.parse().ok()?, high.parse().ok()?);
    (low < high && high < 1_000_000_000).then(|| format!("{}.", low + one_of(high - low + 1)))
}

/// "What date is it today", "which day is Christmas", "what's the date next
/// Wednesday": a word for a day, a question, and which day they mean.
fn the_day_they_ask(said: &str, today: NaiveDate) -> Option<NaiveDate> {
    const ASKS: &[&str] = &["what", "what's", "whats", "which"];
    const AROUND: &[&str] = &[
        "is",
        "it",
        "the",
        "date",
        "day",
        "of",
        "on",
        "will",
        "be",
        "it's",
        "does",
        "fall",
        "tell",
        "me",
        "do",
        "you",
        "know",
        "have",
        "we",
        "now",
        "today",
        "today's",
        "right",
        "currently",
        "again",
        "and",
        "please",
        "for",
        "exactly",
        "exact",
        "current",
    ];
    let words: Vec<&str> = said.split_whitespace().collect();
    let has = |any: &[&str]| words.iter().any(|word| any.contains(word));
    let of_a_day = has(&["date"]) || has(&["day"]) && has(ASKS);
    let asks = has(ASKS) || words.starts_with(&["tell", "me"]) || words.starts_with(&["today's"]);
    if !of_a_day || !asks {
        return None;
    }
    let left: Vec<&str> = words
        .iter()
        .filter(|word| !ASKS.contains(word) && !AROUND.contains(word))
        .copied()
        .collect();
    match left[..] {
        [] => Some(today),
        ["tomorrow"] | ["tomorrow's"] => today.succ_opt(),
        // "Valentine's day" has a word in it that stands around others too.
        _ => day_named(&left.join(" "), today)
            .or_else(|| day_named(&format!("{} day", left.join(" ")), today)),
    }
}

fn calendar_fact(said: &str, today: NaiveDate) -> Option<String> {
    let day = |ahead: i64| {
        (today + chrono::Duration::days(ahead))
            .format("%A, %B %-d")
            .to_string()
    };
    Some(match said {
        "what day is it tomorrow"
        | "what day is tomorrow"
        | "what's tomorrow's date"
        | "what is tomorrow's date" => t!("everyday.tomorrow_is", day = day(1)),
        "what day was it yesterday" | "what day was yesterday" | "what was yesterday's date" => {
            t!("everyday.yesterday_was", day = day(-1))
        }
        "what week is it" | "what week number is it" | "which week is it" => {
            t!("everyday.week", week = today.iso_week().week())
        }
        "what year is it" => t!("everyday.its", year = today.year()),
        "what month is it" => t!("everyday.its_2", format = today.format("%B")),
        _ => {
            let day = the_day_they_ask(said, today)?;
            let named = day.format(t!("engine.its_a_b_d_y")).to_string();
            match day == today {
                true => named,
                false => t!("everyday.that_day", day = day.format("%A, %B %-d, %Y")),
            }
        }
    })
}

/// Lower case, without marks around the words.
fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('\u{2019}', "'");
    let mut words: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| ",.!?\"".contains(c) && c != '.')
                .trim_end_matches('.')
        })
        .filter(|w| !w.is_empty())
        .map(|w| with_its_apostrophe(w).to_string())
        .collect();
    for polite in [
        &["can", "you"][..],
        &["could", "you"],
        &["please"],
        &["hey"],
        &["paco"],
    ] {
        if words.len() > polite.len() && words.iter().zip(polite).all(|(w, p)| w == p) {
            words.drain(..polite.len());
        }
    }
    if words.last().is_some_and(|w| w == "please") {
        words.pop();
    }
    words
}

/// People leave it out when they type fast.
fn with_its_apostrophe(word: &str) -> &str {
    match word {
        "cant" => "can't",
        "dont" => "don't",
        "doesnt" => "doesn't",
        "didnt" => "didn't",
        "isnt" => "isn't",
        "wont" => "won't",
        "im" => "i'm",
        "ive" => "i've",
        "its" => "it's",
        "whats" => "what's",
        "wheres" => "where's",
        "whered" => "where'd",
        "hows" => "how's",
        "thats" => "that's",
        word => word,
    }
}

fn after(words: &[String], starts: &[&str]) -> Option<String> {
    starts.iter().find_map(|start| {
        let count = start.split(' ').count();
        (words.len() >= count && start.split(' ').zip(words).all(|(s, w)| s == w))
            .then(|| words[count..].join(" "))
    })
}

fn web_search(words: &[String]) -> Option<Everyday> {
    if let Some(rest) = after(words, &["google"]) {
        return (!rest.is_empty()).then_some(Everyday::WebSearch {
            words: rest,
            google: true,
        });
    }
    let rest = after(
        words,
        &[
            "search the web for",
            "search the internet for",
            "search online for",
            "look online for",
            "look on the web for",
            "search the web",
        ],
    )
    .or_else(|| {
        let rest = after(words, &["look up", "search for", "search", "find"])?;
        [" online", " on the web", " on the internet"]
            .iter()
            .find_map(|end| rest.strip_suffix(end))
            .map(str::to_string)
    })?;
    (!rest.is_empty()).then_some(Everyday::WebSearch {
        words: rest,
        google: false,
    })
}

/// The picture in "set my background to beach.jpg".
fn wallpaper(text: &str, said: &str) -> Option<String> {
    let names = ["background", "wallpaper", "desktop picture"];
    if !names.iter().any(|name| said.contains(name)) {
        return None;
    }
    let typed: Vec<&str> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| ",!?\"'".contains(c))
                .trim_end_matches('.')
        })
        .collect();
    let picture = [".jpg", ".jpeg", ".png", ".webp"];
    // A name may have spaces: from the word after "to" or "use" to the ending.
    let end = typed
        .iter()
        .position(|w| picture.iter().any(|p| w.to_lowercase().ends_with(p)))?;
    let start = typed[..end]
        .iter()
        .rposition(|w| ["to", "use", "make", "put", "set"].contains(&w.to_lowercase().as_str()))
        .map_or(end, |at| at + 1);
    Some(typed[start..=end].join(" "))
}

/// The name of a color that TalkOS set, from what the system calls it.
pub(super) fn name_of_color(code: &str) -> Option<&'static str> {
    COLORS
        .iter()
        .find(|(_, known)| known.eq_ignore_ascii_case(code))
        .map(|(name, _)| *name)
}

pub(super) fn code_of_color(name: &str) -> Option<&'static str> {
    COLORS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, code)| *code)
}

pub(super) fn is_a_color(name: &str) -> bool {
    COLORS.iter().any(|(known, _)| *known == name)
}

pub(super) const COLORS: &[(&str, &str)] = &[
    ("black", "#000000"),
    ("white", "#ffffff"),
    ("gray", "#808080"),
    ("grey", "#808080"),
    ("red", "#c01c28"),
    ("orange", "#e66100"),
    ("yellow", "#f5c211"),
    ("green", "#26a269"),
    ("teal", "#1b7f79"),
    ("blue", "#1a5fb4"),
    ("navy", "#0b1f3f"),
    ("purple", "#613583"),
    ("pink", "#d56199"),
    ("brown", "#63452c"),
    ("dark gray", "#2b2b2b"),
    ("dark grey", "#2b2b2b"),
    ("light gray", "#c8c8c8"),
    ("light grey", "#c8c8c8"),
    ("dark blue", "#0b1f3f"),
    ("light blue", "#99c1f1"),
    ("dark green", "#123f2a"),
    ("light green", "#8ff0a4"),
    ("dark red", "#5c0f14"),
    ("turquoise", "#30b5a6"),
    ("cyan", "#17a2b8"),
    ("aqua", "#2bc4c9"),
    ("magenta", "#c2188f"),
    ("fuchsia", "#c2188f"),
    ("violet", "#7b3fb5"),
    ("lavender", "#b9a7e0"),
    ("lilac", "#c3a1d9"),
    ("indigo", "#3f2a8c"),
    ("maroon", "#6b1220"),
    ("burgundy", "#6e1a32"),
    ("crimson", "#b0122b"),
    ("scarlet", "#d3261a"),
    ("coral", "#f1705a"),
    ("salmon", "#ee8f7c"),
    ("peach", "#f6b48f"),
    ("gold", "#d4a528"),
    ("golden", "#d4a528"),
    ("silver", "#b8bec6"),
    ("bronze", "#9c6b30"),
    ("copper", "#b06a3b"),
    ("beige", "#e3d5b8"),
    ("cream", "#faf4e2"),
    ("ivory", "#fbf8ea"),
    ("tan", "#c9a97a"),
    ("khaki", "#a89f68"),
    ("olive", "#6b6b1f"),
    ("lime", "#9bd029"),
    ("mint", "#9fe0bd"),
    ("emerald", "#1f9d68"),
    ("amber", "#f0a31a"),
    ("mustard", "#cf9f1c"),
    ("charcoal", "#33383d"),
    ("rose", "#d8627c"),
    ("plum", "#6d2f63"),
    ("sky blue", "#7cc3ee"),
    ("royal blue", "#2f55c8"),
    ("midnight blue", "#10183f"),
    ("hot pink", "#ef4797"),
    ("light pink", "#f5b9d3"),
    ("light purple", "#bfa0df"),
    ("dark purple", "#38194f"),
    ("dark orange", "#b34700"),
];

fn new_ending(words: &[String]) -> Option<Everyday> {
    let rest = after(words, &["rename", "change"])?;
    let small = [
        "all",
        "the",
        "my",
        "every",
        "file",
        "files",
        "extension",
        "extensions",
        "ending",
        "endings",
        "of",
        "from",
        "with",
        "have",
        "those",
        "be",
        "a",
        "an",
        "so",
        "they",
    ];
    let (what, to) = rest.rsplit_once(" to ")?;
    let ending = |said: &str| {
        let mut left = said.split(' ').filter(|w| !small.contains(w));
        let word = left.next()?.trim_start_matches(['*', '.']);
        // Endings are short, and real ones have no marks in them.
        (left.next().is_none()
            && (1..=5).contains(&word.len())
            && word.chars().all(|c| c.is_ascii_alphanumeric()))
        .then(|| word.to_string())
    };
    if !["all ", "every ", "files", "*."]
        .iter()
        .any(|w| what.contains(w))
    {
        return None;
    }
    let (what, folder) = match what.split_once(" in ") {
        Some((what, folder)) => (what, Some(folder.trim_start_matches("my ").to_string())),
        None => (what, None),
    };
    Some(Everyday::NewEnding {
        from: ending(what)?,
        to: ending(to)?,
        folder: folder.map(|f| f.trim_end_matches(" folder").to_string()),
    })
}

/// "which files in Documents have the word budget in them"
fn files_with(words: &[String]) -> Option<Everyday> {
    let rest = after(
        words,
        &[
            "which files",
            "what files",
            "which of my files",
            "find files",
            "find all files",
            "find the files",
            "show me files",
            "show me the files",
        ],
    )?;
    let rest = rest.trim_end_matches(" in them").trim_end_matches(" in it");
    let mut link = None;
    for has in [
        " have ",
        " contain ",
        " mention ",
        " that say ",
        " say ",
        " with ",
        " containing ",
    ] {
        if let Some((before, after)) = format!(" {rest}").split_once(has) {
            link = Some((before.trim().to_string(), after.trim().to_string()));
            break;
        }
    }
    let (before, after) = link?;
    let mut wanted = after
        .trim_start_matches("the ")
        .trim_start_matches("words ")
        .trim_start_matches("word ")
        .to_string();
    let clean = |folder: &str| {
        folder
            .trim_start_matches("in ")
            .trim_start_matches("my ")
            .trim_start_matches("the ")
            .trim_end_matches(" that")
            .trim_end_matches(" folder")
            .to_string()
    };
    let folder = if before.starts_with("in ") {
        clean(&before)
    } else {
        let (what, folder) = wanted.rsplit_once(" in ")?;
        let folder = clean(folder);
        wanted = what.to_string();
        folder
    };
    let wanted = wanted.trim_matches(['"', '\'']).to_string();
    (!wanted.is_empty() && !folder.is_empty() && !folder.contains(" and ")).then_some(
        Everyday::FilesWith {
            words: wanted,
            folder,
        },
    )
}

/// "how many PDFs do I have", "count the photos in downloads"
fn how_many(words: &[String]) -> Option<Everyday> {
    let rest = after(words, &["how many", "count how many", "count all", "count"])?;
    let rest = rest
        .trim_start_matches("my ")
        .trim_start_matches("the ")
        .replace(" do i have", "")
        .replace(" are there", "")
        .replace(" i have", "")
        .replace(" are", "");
    let (what, folder) = match rest.split_once(" in ") {
        Some((what, folder)) => (
            what,
            Some(
                folder
                    .trim_start_matches("my ")
                    .trim_start_matches("the ")
                    .trim_end_matches(" folder")
                    .to_string(),
            ),
        ),
        None => (rest.as_str(), None),
    };
    let what = what.trim_end_matches(" files").trim();
    let kind = match what {
        "pdf" | "pdfs" => Kind::Pdf,
        "photos" | "pictures" | "images" => Kind::Picture,
        "videos" | "movies" => Kind::Video,
        "songs" | "music" => Kind::Audio,
        "spreadsheets" => Kind::Spreadsheet,
        "presentations" => Kind::Presentation,
        "folders" => Kind::Folder,
        _ => return None,
    };
    (words.first()? != "count" || words.len() > 1).then_some(Everyday::HowMany(kind, folder))
}

fn slow_network_asked(said: &str) -> bool {
    let net = ["wifi", "wi-fi", "internet", "network", "connection"]
        .iter()
        .any(|w| said.split(' ').any(|x| x == *w));
    let slow = ["slow", "so slow", "laggy", "acting up", "bad"]
        .iter()
        .any(|end| said.ends_with(end));
    let mine = [
        "why is ",
        "find out why ",
        "figure out why ",
        "check why ",
        "my ",
        "the ",
        "is my ",
    ]
    .iter()
    .any(|start| said.starts_with(start));
    net && slow && mine
}

/// What ping says in the end: how much got lost, in percent, and how long it
/// took on average, in milliseconds.
fn ping_result(printed: &str) -> Option<(f64, f64)> {
    let lost = printed
        .split(", ")
        .find_map(|part| part.trim().split_once("% packet loss"))?
        .0
        .parse()
        .ok()?;
    let average = printed
        .lines()
        .find_map(|line| line.split_once("min/avg/max"))
        .and_then(|(_, rest)| rest.split_once(" = ")?.1.split('/').nth(1)?.parse().ok())
        .unwrap_or(f64::INFINITY);
    Some((lost, average))
}

/// "what did I do yesterday", "which files did I change last week"
fn what_i_did(said: &str, today: NaiveDate) -> Option<Everyday> {
    let into_the_week = i64::from(today.weekday().num_days_from_monday());
    let (rest, from, to, name) = [
        (" today", 0, 0, "today"),
        (" yesterday", 1, 1, "yesterday"),
        (" this week", into_the_week, 0, "this week"),
        (
            " last week",
            into_the_week + 7,
            into_the_week + 1,
            "last week",
        ),
    ]
    .into_iter()
    .find_map(|(end, from, to, name)| Some((said.strip_suffix(end)?, from, to, name)))?;
    let asks = [
        "what did i do",
        "what have i done",
        "what did i work on",
        "what did i change",
        "which files did i change",
        "what files did i change",
        "which of my files did i change",
        "which files did i work on",
        "what files did i work on",
        "what was i working on",
        "show me what i did",
        "show me what i worked on",
    ];
    asks.contains(&rest)
        .then_some(Everyday::WhatIDid(from, to, name))
}

fn back_up(words: &[String]) -> Option<String> {
    let rest = after(
        words,
        &[
            "back up",
            "backup",
            "make a backup of",
            "make a back up of",
            "create a backup of",
        ],
    )?;
    let what = rest
        .split(" with ")
        .next()?
        .trim_start_matches("my ")
        .trim_start_matches("the ")
        .trim_end_matches(" folder");
    // "back up my documents to the usb stick" is more than this.
    (!what.is_empty() && what.split(' ').count() <= 3 && !what.contains(" to "))
        .then(|| what.to_string())
}

fn tidy(words: &[String]) -> Option<String> {
    let folder = after(
        words,
        &[
            "sort", "tidy up", "tidy", "organize", "organise", "clean up", "sort out",
        ],
    )?;
    let folder = folder
        .trim_end_matches(" by type")
        .trim_end_matches(" by kind")
        .trim_start_matches("my ")
        .trim_start_matches("the ");
    // Whatever is called a folder is one.
    if let Some(name) = folder.strip_suffix(" folder") {
        return (!["a", "this", "that", ""].contains(&name)).then(|| name.to_string());
    }
    // "dls": what is short for one of them.
    let short = |name: &str| {
        let mut letters = name.chars();
        (3..=6).contains(&folder.len())
            && folder.chars().next() == name.chars().next()
            && name.ends_with('s') == folder.ends_with('s')
            && folder.chars().all(|c| letters.any(|l| l == c))
    };
    if ["downloads", "documents", "pictures"]
        .into_iter()
        .any(short)
    {
        return Some(folder.to_string());
    }
    [
        "downloads",
        "download",
        "desktop",
        "documents",
        "pictures",
        "home",
    ]
    .contains(&folder)
    .then(|| folder.to_string())
}

// ---------------------------------------------------------------------------
// Units
// ---------------------------------------------------------------------------

/// What it measures, its size in the base unit, and its names.
type Unit = (&'static str, f64, &'static [&'static str]);

const UNITS: &[Unit] = &[
    ("length", 0.001, &["mm", "millimeter", "millimeters"]),
    ("length", 0.01, &["cm", "centimeter", "centimeters"]),
    ("length", 1.0, &["m", "meter", "meters", "metre", "metres"]),
    (
        "length",
        1000.0,
        &["km", "kilometer", "kilometers", "kilometre", "kilometres"],
    ),
    ("length", 0.0254, &["inch", "inches"]),
    ("length", 0.3048, &["ft", "foot", "feet"]),
    ("length", 0.9144, &["yard", "yards"]),
    ("length", 1609.344, &["mile", "miles"]),
    ("weight", 1.0, &["g", "gram", "grams"]),
    (
        "weight",
        1000.0,
        &["kg", "kilo", "kilos", "kilogram", "kilograms"],
    ),
    ("weight", 28.349_523_125, &["oz", "ounce", "ounces"]),
    ("weight", 453.592_37, &["lb", "lbs", "pound", "pounds"]),
    (
        "volume",
        1.0,
        &["ml", "milliliter", "milliliters", "millilitres"],
    ),
    (
        "volume",
        1000.0,
        &["l", "liter", "liters", "litre", "litres"],
    ),
    ("volume", 4.928_921_594, &["teaspoon", "teaspoons", "tsp"]),
    (
        "volume",
        14.786_764_781,
        &["tablespoon", "tablespoons", "tbsp"],
    ),
    ("volume", 236.588_236_5, &["cup", "cups"]),
    ("volume", 473.176_473, &["pint", "pints"]),
    ("volume", 3_785.411_784, &["gallon", "gallons"]),
    ("speed", 1.0, &["kph", "kmh", "km/h"]),
    ("speed", 1.609_344, &["mph"]),
    ("data", 1.0, &["mb", "megabyte", "megabytes"]),
    ("data", 1000.0, &["gb", "gigabyte", "gigabytes"]),
    ("data", 1_000_000.0, &["tb", "terabyte", "terabytes"]),
    ("time", 1.0, &["second", "seconds"]),
    ("time", 60.0, &["minute", "minutes"]),
    ("time", 3600.0, &["hour", "hours"]),
    ("time", 86_400.0, &["day", "days"]),
    ("time", 604_800.0, &["week", "weeks"]),
    ("heat", 0.0, &["c", "celsius", "centigrade", "°c"]),
    ("heat", 1.0, &["f", "fahrenheit", "°f"]),
];

fn unit(word: &str) -> Option<&'static Unit> {
    UNITS.iter().find(|(_, _, names)| names.contains(&word))
}

fn convert(words: &[String]) -> Option<String> {
    let small = [
        "convert", "what", "what's", "is", "are", "how", "much", "many", "degrees", "the", "a",
        "an", "there",
    ];
    // "a pound" is one pound.
    let one = words
        .windows(2)
        .find(|w| ["a", "an"].contains(&w[0].as_str()) && unit(&w[1]).is_some())
        .map(|_| 1.0);
    let left: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !small.contains(w))
        .collect();
    let number = |w: &str| {
        w.replace(',', "")
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
    };
    let (count, from, to) = match left.as_slice() {
        // "5 miles in km"
        [n, from, "to" | "in" | "into" | "as", to] => (number(n)?, *from, *to),
        // "how many km in 5 miles", "how many km is 5 miles"
        [to, "in" | "from", n, from] => (number(n)?, *from, *to),
        [to, "in", from] => (one?, *from, *to),
        [to, n, from] if words.starts_with(&["how".into(), "many".into()]) => {
            (number(n)?, *from, *to)
        }
        _ => return None,
    };
    let (from, to) = (unit(from)?, unit(to)?);
    if from.0 != to.0 {
        return None;
    }
    let result = match (from.0, from.1 == to.1) {
        (_, true) => count,
        ("heat", _) if from.1 == 0.0 => count * 9.0 / 5.0 + 32.0,
        ("heat", _) => (count - 32.0) * 5.0 / 9.0,
        _ => count * from.1 / to.1,
    };
    // Enough digits to be useful, no more.
    let digits = if result.abs() >= 100.0 || result == 0.0 {
        1
    } else {
        2 - (result.abs().log10().floor() as i32).min(0)
    };
    let scale = 10f64.powi(digits);
    let result = (result * scale).round() / scale;
    let name = |unit: &Unit, n: f64| match (unit.0, unit.2) {
        ("heat", names) => format!("degrees {}", names[1][..1].to_uppercase() + &names[1][1..]),
        (_, names) if n == 1.0 => names
            .iter()
            .find(|name| name.len() > 3 && !name.ends_with('s'))
            .unwrap_or(&names[0])
            .to_string(),
        (_, names) => names
            .iter()
            .find(|name| name.len() > 3 && name.ends_with('s') || **name == "feet")
            .unwrap_or(&names[0])
            .to_string(),
    };
    Some(t!(
        "everyday.is",
        amount = count,
        unit = name(from, count),
        result = result,
        other_unit = name(to, result)
    ))
}

// ---------------------------------------------------------------------------
// Days
// ---------------------------------------------------------------------------

pub(super) fn month(word: &str) -> Option<u32> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    MONTHS
        .iter()
        .position(|m| *m == word || (word.len() == 3 && m.starts_with(word)))
        .map(|at| at as u32 + 1)
}

/// The next time a day comes round, counting from `today`.
pub(super) fn day_named(said: &str, today: NaiveDate) -> Option<NaiveDate> {
    let said = said
        .trim_start_matches("the ")
        .trim_start_matches("next ")
        .trim_start_matches("on ");
    let yearly = |month: u32, day: u32| {
        (0..5)
            .filter_map(|ahead| NaiveDate::from_ymd_opt(today.year() + ahead, month, day))
            .find(|date| *date >= today)
    };
    let fourth_thursday = || {
        (0..2)
            .filter_map(|ahead| {
                NaiveDate::from_weekday_of_month_opt(today.year() + ahead, 11, Weekday::Thu, 4)
            })
            .find(|date| *date >= today)
    };
    match said {
        "christmas" | "christmas day" | "xmas" => return yearly(12, 25),
        "christmas eve" => return yearly(12, 24),
        "new year" | "new year's" | "new years" | "new year's day" => return yearly(1, 1),
        "new year's eve" => return yearly(12, 31),
        "halloween" => return yearly(10, 31),
        "valentine's" | "valentine's day" | "valentines day" => return yearly(2, 14),
        "thanksgiving" => return fourth_thursday(),
        _ => {}
    }
    if let Ok(weekday) = said.parse::<Weekday>() {
        let ahead =
            (weekday.num_days_from_monday() + 7 - today.weekday().num_days_from_monday()) % 7;
        let ahead = if ahead == 0 { 7 } else { ahead };
        return today.checked_add_days(chrono::Days::new(ahead.into()));
    }
    let parts: Vec<&str> = said
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty() && *w != "of" && *w != "the")
        .collect();
    let day_number = |w: &str| {
        w.trim_end_matches(|c: char| c.is_ascii_alphabetic())
            .parse::<u32>()
            .ok()
            .filter(|d| (1..=31).contains(d))
    };
    match parts.as_slice() {
        [one] => yearly(month(one)?, 1),
        [a, b] => match (month(a), month(b)) {
            (Some(m), None) => yearly(m, day_number(b)?),
            (None, Some(m)) => yearly(m, day_number(a)?),
            _ => None,
        },
        [a, b, year] => {
            let year = year.parse().ok()?;
            match (month(a), month(b)) {
                (Some(m), None) => NaiveDate::from_ymd_opt(year, m, day_number(b)?),
                (None, Some(m)) => NaiveDate::from_ymd_opt(year, m, day_number(a)?),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The last time that day was, counting back from `today`.
pub(super) fn day_before(said: &str, today: NaiveDate) -> Option<NaiveDate> {
    let said = said
        .trim()
        .trim_start_matches("last ")
        .trim_start_matches("on ");
    match said {
        "today" | "this morning" | "tonight" | "this afternoon" => return Some(today),
        "yesterday" | "last night" | "night" => return today.pred_opt(),
        "the day before yesterday" => return today.checked_sub_days(chrono::Days::new(2)),
        _ => {}
    }
    let next = day_named(said, today)?;
    if next <= today {
        return Some(next);
    }
    if said.parse::<Weekday>().is_ok() {
        return next.checked_sub_days(chrono::Days::new(7));
    }
    // With a year it is that very day, and otherwise the last one.
    if said.split_whitespace().count() > 2 {
        return None;
    }
    next.with_year(next.year() - 1)
}

/// A date inside a longer sentence: "Your birthday is March 3."
fn day_within(sentence: &str, today: NaiveDate) -> Option<NaiveDate> {
    let words = words(sentence);
    words
        .windows(2)
        .filter(|pair| pair.iter().any(|w| month(w).is_some()))
        .find_map(|pair| day_named(&pair.join(" "), today))
}

// ---------------------------------------------------------------------------
// The time somewhere else
// ---------------------------------------------------------------------------

/// Big places that are not in the list of time zones by their own name.
const PLACES: &[(&str, &str)] = &[
    ("san francisco", "America/Los_Angeles"),
    ("california", "America/Los_Angeles"),
    ("seattle", "America/Los_Angeles"),
    ("las vegas", "America/Los_Angeles"),
    ("san diego", "America/Los_Angeles"),
    ("portland", "America/Los_Angeles"),
    ("salt lake city", "America/Denver"),
    ("colorado", "America/Denver"),
    ("arizona", "America/Phoenix"),
    ("texas", "America/Chicago"),
    ("dallas", "America/Chicago"),
    ("houston", "America/Chicago"),
    ("austin", "America/Chicago"),
    ("nyc", "America/New_York"),
    ("boston", "America/New_York"),
    ("miami", "America/New_York"),
    ("florida", "America/New_York"),
    ("atlanta", "America/New_York"),
    ("washington", "America/New_York"),
    ("philadelphia", "America/New_York"),
    ("hawaii", "Pacific/Honolulu"),
    ("uk", "Europe/London"),
    ("england", "Europe/London"),
    ("scotland", "Europe/London"),
    ("edinburgh", "Europe/London"),
    ("barcelona", "Europe/Madrid"),
    ("munich", "Europe/Berlin"),
    ("frankfurt", "Europe/Berlin"),
    ("hamburg", "Europe/Berlin"),
    ("milan", "Europe/Rome"),
    ("geneva", "Europe/Zurich"),
    ("cape town", "Africa/Johannesburg"),
    ("mumbai", "Asia/Kolkata"),
    ("delhi", "Asia/Kolkata"),
    ("bangalore", "Asia/Kolkata"),
    ("china", "Asia/Shanghai"),
    ("beijing", "Asia/Shanghai"),
    ("osaka", "Asia/Tokyo"),
    ("kyoto", "Asia/Tokyo"),
    ("bali", "Asia/Makassar"),
    ("rio", "America/Sao_Paulo"),
    ("korea", "Asia/Seoul"),
    ("vietnam", "Asia/Ho_Chi_Minh"),
];

const BIG_CITIES: &[&str] = &[
    "New York",
    "Chicago",
    "Denver",
    "Los Angeles",
    "Toronto",
    "Vancouver",
    "Sydney",
    "Melbourne",
    "Perth",
    "Brisbane",
    "Mexico City",
    "Tijuana",
    "Sao Paulo",
    "Manaus",
    "Moscow",
    "Vladivostok",
    "Jakarta",
];

enum Zone {
    One(String),
    /// A country with more than one, by the names of some cities.
    Several(Vec<String>),
}

/// Whether the clock of a place is known by this name.
pub(super) fn is_a_place(name: &str) -> bool {
    let read = |file: &str| {
        std::fs::read_to_string(Path::new("/usr/share/zoneinfo").join(file)).unwrap_or_default()
    };
    zone_of(name, &read("zone.tab"), &read("iso3166.tab")).is_some()
}

/// The time zone of a place, from the lists every Linux system has.
fn zone_of(place: &str, zones: &str, countries: &str) -> Option<Zone> {
    let place = place.trim_start_matches("the ");
    if let Some((_, zone)) = PLACES.iter().find(|(name, _)| *name == place) {
        return Some(Zone::One((*zone).to_string()));
    }
    let rows: Vec<(&str, &str)> = zones
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut parts = line.split('\t');
            Some((parts.next()?, parts.nth(1)?))
        })
        .collect();
    let city = |zone: &str| {
        zone.rsplit('/')
            .next()
            .unwrap_or(zone)
            .replace('_', " ")
            .to_string()
    };
    if let Some((_, zone)) = rows
        .iter()
        .find(|(_, zone)| city(zone).to_lowercase() == place)
    {
        return Some(Zone::One((*zone).to_string()));
    }
    let code = countries
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .find(|(_, name)| name.to_lowercase() == place)?
        .0;
    let mut there: Vec<&str> = rows
        .iter()
        .filter(|(country, _)| *country == code)
        .map(|(_, zone)| *zone)
        .collect();
    match there.len() {
        0 => None,
        1 => there.pop().map(|zone| Zone::One(zone.to_string())),
        _ => {
            // The cities people know first.
            there.sort_by_key(|zone| !BIG_CITIES.contains(&city(zone).as_str()));
            Some(Zone::Several(there.into_iter().take(5).map(city).collect()))
        }
    }
}

// ---------------------------------------------------------------------------
// Lists
// ---------------------------------------------------------------------------

/// "add bread to my shopping list". A list is a text file in Documents with
/// one thing on each line, so it can be read and changed without TalkOS.
fn lists(text: &str) -> Option<Everyday> {
    let words = words(text);
    let joined = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| "!?\"".contains(c)))
        .collect::<Vec<_>>()
        .join(" ");
    let joined = joined.trim_end_matches('.').to_string();
    let low = joined.to_lowercase();
    // Where the words start again in what was typed, to keep capital letters.
    let typed = |low_part: &str| {
        low.find(low_part)
            .filter(|_| low.len() == joined.len())
            .and_then(|at| joined.get(at..at + low_part.len()))
            .unwrap_or(low_part)
            .to_string()
    };
    let named = |name: &str| {
        let name = name
            .trim_start_matches("my ")
            .trim_start_matches("the ")
            .trim_start_matches("a ")
            .trim();
        let fine = (1..=LONGEST_LIST_NAME).contains(&name.split_whitespace().count())
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || c == ' ' || c == '-')
            && !["file", "files", "folder", "folders", "app", "apps", "price"]
                .iter()
                .any(|no| name.split(' ').any(|w| w == *no));
        fine.then(|| match name {
            "to do" | "todo" => "to-do".to_string(),
            "groceries" | "grocery" => "shopping".to_string(),
            other => other.to_string(),
        })
    };
    if after(&words, &["add", "put", "write"]).is_some() {
        // As typed: the words have lost their commas.
        let verb = format!("{} ", words.first()?);
        let start = low
            .match_indices(&verb)
            .map(|(at, _)| at)
            .find(|at| *at == 0 || low[..*at].ends_with(' '))?;
        let rest = &low[start + verb.len()..];
        // "Put paint and tape on a new list called shed"
        let by_name = ["called ", "named "].iter().find_map(|link| {
            let (before, name) = rest.split_once(&format!(" list {link}"))?;
            let (items, _) = [
                " on a", " onto a", " to a", " in a", " on my", " on the", " to my",
            ]
            .iter()
            .find_map(|on| before.trim_end_matches(" new").rsplit_once(on))
            .filter(|(_, left)| left.is_empty())?;
            Some((items, name))
        });
        if let Some((items, name)) = by_name {
            return Some(Everyday::AddToList {
                list: named(name.trim_end_matches(" list"))?,
                items: items_in(&typed(items)),
                new: false,
            });
        }
        let (items, list) = ["onto", "on", "to"].iter().find_map(|link| {
            [" my ", " the "]
                .iter()
                .find_map(|whose| rest.rsplit_once(&format!(" {link}{whose}")))
        })?;
        let list = named(list.strip_suffix(" list")?)?;
        return Some(Everyday::AddToList {
            list,
            items: items_in(&typed(items)),
            new: false,
        });
    }
    if let Some(rest) = after(
        &words,
        &["take", "remove", "cross", "strike", "delete", "check"],
    ) {
        let rest = rest.replace(" off of ", " off ");
        let (item, list) = [" off my ", " off the ", " from my ", " from the "]
            .iter()
            .find_map(|link| rest.split_once(link))?;
        let list = named(list.strip_suffix(" list")?)?;
        return Some(Everyday::OffTheList {
            list,
            item: item.trim_start_matches("the ").to_string(),
        });
    }
    if let Some(rest) = after(
        &words,
        &[
            "what's on",
            "what is on",
            "show me",
            "show",
            "read me",
            "read",
            "open",
        ],
    ) {
        let list = rest
            .strip_prefix("my ")
            .or_else(|| rest.strip_prefix("the "))?;
        return Some(Everyday::ShowList(named(list.strip_suffix(" list")?)?));
    }
    let making = after(
        &words,
        &["make me", "make", "start", "create", "write me", "write"],
    )?;
    let making = making
        .strip_prefix("a ")
        .or_else(|| making.strip_prefix("my "))
        .or_else(|| making.strip_prefix("another "))?;
    let making = making.strip_prefix("new ").unwrap_or(making);
    // With a name of its own: "a list called garden, with tomatoes and beans".
    if let Some(rest) = making.strip_prefix("list ") {
        let rest = ["called ", "named ", "and call it ", "with the name "]
            .iter()
            .find_map(|link| rest.strip_prefix(link))?;
        let (name, items) = [" with ", ": "]
            .iter()
            .find_map(|link| rest.split_once(link))
            .unwrap_or((rest, ""));
        return Some(Everyday::AddToList {
            list: named(name.trim_end_matches(',').trim_end_matches(" list"))?,
            items: items_in(&typed(items)),
            new: true,
        });
    }
    let (list, items) = match making.split_once(" list") {
        Some((list, rest)) => (list, rest.trim_start_matches(':').trim()),
        None => return None,
    };
    let items = ["with ", "for ", "of ", "that has ", "containing "]
        .iter()
        .find_map(|link| items.strip_prefix(link))
        .unwrap_or(items);
    let list = named(list)?;
    // An invented list is work for the model: "a packing list for Norway".
    let empty = items.is_empty();
    if !empty && !(low.contains(" list with ") || low.contains(" list: ")) {
        return None;
    }
    if empty && !["shopping", "to-do", "packing", "wish", "reading"].contains(&list.as_str()) {
        return None;
    }
    let from = low.find(" list with ").or_else(|| low.find(" list: "));
    let items = from
        .filter(|_| low.len() == joined.len())
        .and_then(|at| joined.get(at..))
        .and_then(|part| part.trim_start().split_once(' '))
        .map(|(_, items)| items.trim_start_matches("with ").to_string())
        .unwrap_or_default();
    Some(Everyday::AddToList {
        list,
        items: items_in(&items),
        new: true,
    })
}

const LONGEST_LIST_NAME: usize = 3;

fn items_in(said: &str) -> Vec<String> {
    said.replace(" and ", ",")
        .replace(" & ", ",")
        .split(',')
        .map(|item| {
            let item = item.trim();
            item.strip_prefix("and ")
                .or_else(|| item.strip_prefix("some "))
                .unwrap_or(item)
                .to_string()
        })
        .filter(|item| !item.is_empty())
        .collect()
}

/// "milk, eggs and bread"
pub(super) fn together(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => t!("everyday.and", most = most.join(", "), last = last),
    }
}

// ---------------------------------------------------------------------------
// The trash
// ---------------------------------------------------------------------------

struct Thrown {
    /// What the trash calls it, which is not always its own name.
    id: String,
    was: PathBuf,
    when: String,
}

/// What is in the trash, newest first.
fn thrown_away(home: &Path) -> Vec<Thrown> {
    let trash = home.join(".local/share/Trash");
    let mut all: Vec<Thrown> = std::fs::read_dir(trash.join("info"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name().to_string_lossy().into_owned();
            let id = file.strip_suffix(".trashinfo")?.to_string();
            let info = std::fs::read_to_string(entry.path()).ok()?;
            let line = |key: &str| {
                info.lines()
                    .find_map(|l| l.strip_prefix(key))
                    .map(str::to_string)
            };
            Some(Thrown {
                was: PathBuf::from(decoded(&line("Path=")?)),
                when: line("DeletionDate=").unwrap_or_default(),
                id,
            })
        })
        .filter(|thrown| trash.join("files").join(&thrown.id).exists())
        .collect();
    all.sort_by(|a, b| b.when.cmp(&a.when));
    all
}

/// Undo the `%20` way of writing a path.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match code {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------
// Doing it
// ---------------------------------------------------------------------------

const KINDS: &[Kind] = &[
    Kind::Picture,
    Kind::Video,
    Kind::Audio,
    Kind::Pdf,
    Kind::Document,
    Kind::Spreadsheet,
    Kind::Presentation,
    Kind::Archive,
];

fn folder_for(kind: Kind) -> &'static str {
    match kind {
        Kind::Picture => "Pictures",
        Kind::Video => "Videos",
        Kind::Audio => "Music",
        Kind::Pdf => "PDFs",
        Kind::Document => "Documents",
        Kind::Spreadsheet => "Spreadsheets",
        Kind::Presentation => "Presentations",
        _ => "Archives",
    }
}

impl Assistant {
    pub(super) fn everyday(
        &mut self,
        session: &mut Session,
        ask: Everyday,
        progress: OnProgress,
    ) -> Reply {
        match ask {
            Everyday::Say(text) => Reply::say(text),
            Everyday::Offer(text, choices) => choices
                .iter()
                .fold(Reply::say(text), |reply, (label, say)| {
                    reply.choice(*label, *say)
                }),
            Everyday::TimeIn(place) => self.time_in(&place),
            Everyday::DaysUntil(day) => self.days_until(&day),
            Everyday::IsTheMicOn => {
                if self.settings.voice.listen {
                    Reply::say(t!("everyday.only_while_you_press_the_microphone"))
                        .choice(t!("everyday.turn_it_off"), "microphone off")
                } else {
                    Reply::say(t!("everyday.no_the_microphone_is_off_and"))
                }
            }
            Everyday::WhereDoesMyDataGo => match self.settings.ai.mode {
                AiMode::Local => Reply::say(t!("everyday.nowhere_everything_i_know_is_on"))
                    .choice(t!("everyday.what_you_keep"), "what do you store")
                    .choice(t!("everyday.what_was_sent"), "what was sent"),
                _ => Reply::say(t!("everyday.you_turned_the_cloud_on_so"))
                    .choice(t!("everyday.what_was_sent"), "what was sent")
                    .choice(t!("everyday.local_only"), "local only"),
            },
            Everyday::WhatIsInTheTrash => self.show_trash(true),
            Everyday::FromTheTrash(name) => self.put_back_from_trash(&name),
            Everyday::NewEnding { from, to, folder } => {
                self.new_ending(session, &from, &to, folder.as_deref(), progress)
            }
            Everyday::Name(what, command) => {
                let told = self.run_quietly(command);
                match told.stdout.trim() {
                    "" => Reply::sorry(t!("everyday.i_couldnt_work_that_out")),
                    name => Reply::say(format!("{what} {name}.")),
                }
            }
            Everyday::WhyIsItSlow => self.slow_network(progress),
            Everyday::FilesWith { words, folder } => self.files_with(&words, &folder),
            Everyday::HowMany(kind, folder) => self.how_many(kind, folder.as_deref()),
            Everyday::GetModel => self.get_model(session, progress),
            Everyday::RemoveModel => self.remove_model(session, progress),
            Everyday::HowIsTheDownload => self.how_is_the_download(),
            Everyday::StopTheDownload => self.stop_the_download(),
            Everyday::WhatNeedsNoQuestion => self.what_needs_no_question(),
            Everyday::AskAgain => self.ask_again(),
            Everyday::MyName => match self.learned.name() {
                Some(name) => Reply::say(t!("everyday.youre", name = name)),
                None => Reply::say(t!("everyday.you_havent_told_me_yet_say")),
            },
            Everyday::MostMemory => self.most_memory(),
            Everyday::Uuid => Reply::say(uuid::Uuid::new_v4().to_string()),
            Everyday::AppsHere => self.apps_here(),
            Everyday::IsInstalled(name) => self.is_installed(&name),
            Everyday::WebSearch { words, google } => {
                let engine = if google {
                    "https://www.google.com/search?q="
                } else {
                    // The one that keeps no record of who asked.
                    "https://duckduckgo.com/?q="
                };
                let address = format!("{engine}{}", for_an_address(&words));
                self.launch_target(&format!("a web search for {words}"), &address)
            }
            Everyday::Wallpaper(name) => self.wallpaper(&name),
            Everyday::OneColor(wish) => self.one_color(&wish),
            Everyday::Updates => self.updates(),
            Everyday::Upkeep(ask) => self.upkeep(session, ask, progress),
            Everyday::Updating(ask) => self.updating(ask),
            Everyday::HowPrivate => self.how_private(),
            Everyday::MakeRoom(keep) => self.make_room(session, keep, progress),
            Everyday::LastFile => self.last_file(),
            Everyday::WhatIDid(from, to, name) => self.what_you_did(from, to, name),
            Everyday::BackUp(folder) => self.back_up(session, &folder, progress),
            Everyday::AddToList { list, items, new } => {
                self.add_to_list(session, &list, items, new)
            }
            Everyday::OffTheList { list, item } => self.off_the_list(&list, &item),
            Everyday::ShowList(list) => self.show_list(&list),
            Everyday::Tidy(folder) => self.tidy(session, &folder, progress),
        }
    }

    fn time_in(&mut self, place: &str) -> Reply {
        let read = |name: &str| {
            std::fs::read_to_string(Path::new("/usr/share/zoneinfo").join(name)).unwrap_or_default()
        };
        let shown: Vec<String> = place.split(' ').map(capital).collect();
        let shown = shown.join(" ");
        match zone_of(place, &read("zone.tab"), &read("iso3166.tab")) {
            Some(Zone::One(zone)) => {
                let told = self.look_up(&said_at::by_the_clock(&t!(
                    "everyday.tz_date__i_m_p",
                    zone = quote(&zone)
                )));
                let time = told.stdout.trim();
                if told.success() && !time.is_empty() {
                    Reply::say(t!("everyday.its_in", time = time, shown = shown))
                } else {
                    Reply::sorry(t!("everyday.i_couldnt_work_that_out"))
                }
            }
            Some(Zone::Several(cities)) => cities.iter().fold(
                Reply::say(t!("everyday.has_more_than_one_time_near", shown = shown)),
                |reply, city| {
                    reply.choice(
                        city.as_str(),
                        format!("what time is it in {}", city.to_lowercase()),
                    )
                },
            ),
            None => Reply::say(t!("everyday.i_dont_know_by_its_time", shown = shown)),
        }
    }

    fn apps_here(&mut self) -> Reply {
        let mut names: Vec<String> = (self.parts.apps)().into_iter().map(|a| a.name).collect();
        names.sort_by_key(|name| name.to_lowercase());
        names.dedup();
        if names.is_empty() {
            return Reply::sorry(t!("everyday.i_dont_see_any_apps_with"));
        }
        Reply::say(t!("everyday.of_them_say_open_and_a", names = names.len()))
            .details(names.join(", "))
    }

    fn is_installed(&mut self, name: &str) -> Reply {
        if let Found::One(app) = apps::find(&(self.parts.apps)(), name) {
            return Reply::say(t!("everyday.yes_is_here", name = app.name))
                .choice(t!("everyday.open_it"), format!("open {}", app.name));
        }
        let package = name.to_lowercase().replace(' ', "-");
        let plain = package.starts_with(|c: char| c.is_ascii_alphanumeric())
            && package
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
        if plain {
            let version = self.run_quietly(&format!(
                "dpkg-query -W -f '${{db:Status-Abbrev}} ${{Version}}' {package} 2>/dev/null"
            ));
            if let Some(version) = version.stdout.trim().strip_prefix("ii ") {
                return Reply::say(t!(
                    "everyday.yes_is_installed",
                    package = package,
                    version = version.trim()
                ));
            }
            // Python is called python3 here, and some come without a package.
            let command = self.run_quietly(&format!(
                "command -v {package} || ls /usr/bin /usr/local/bin | grep -xE '{}[0-9.]*' | head -n 1",
                package.replace('+', "[+]").replace('.', "[.]")
            ));
            if let Some(found) = command
                .stdout
                .trim()
                .rsplit('/')
                .next()
                .filter(|c| !c.is_empty())
            {
                return Reply::say(t!("everyday.yes_its_here_as_the_command", found = found));
            }
        }
        let reply = Reply::say(t!("everyday.no_i_dont_see_on_this", name = capital(name)));
        if plain {
            reply.choice(t!("everyday.install_it"), format!("install {package}"))
        } else {
            reply
        }
    }

    /// A picture behind the windows, for the light and the dark style.
    fn wallpaper(&mut self, name: &str) -> Reply {
        if !self.parts.desktop.has_preferences() {
            return Reply::sorry(t!("everyday.i_dont_know_where_this_desktop"));
        }
        let Some(picture) = self.picture_called(name) else {
            return Reply::missed(t!("everyday.i_cant_find_a_picture_called", name = name));
        };
        self.use_picture(&picture)
    }

    pub(super) fn use_picture(&mut self, picture: &Path) -> Reply {
        if !self.parts.desktop.has_preferences() {
            return Reply::sorry(t!("everyday.i_dont_know_where_this_desktop"));
        }
        let copy = match self.keep_as_background(picture) {
            Ok(copy) => copy,
            Err(e) => return Reply::sorry(t!("get_picture.not_saved", e = e)),
        };
        let picture = copy.as_deref().unwrap_or(picture);
        let address: Vec<String> = picture
            .to_string_lossy()
            .split('/')
            .map(for_an_address)
            .collect();
        let address = format!("'file://{}'", address.join("/"));
        let shown = paths::friendly(picture);
        let name = picture.file_name().unwrap_or_default().to_string_lossy();
        let says = match copy.is_some() {
            true => t!("as_background.is_it_and_is_kept", name = name),
            false => t!("everyday.is_your_background_now", shown = shown),
        };
        let undo = copy.as_deref().map(as_background::without);
        self.background(
            &says,
            t!("everyday.the_desktop_didnt_take_that_picture"),
            &[
                ("picture-uri", &address),
                ("picture-uri-dark", &address),
                // After a plain color, no picture shows until this says how.
                ("picture-options", "'zoom'"),
            ],
            undo.into_iter().collect(),
        )
    }

    /// One color, for the light and the dark style. The picture is kept, so
    /// undo has it back.
    pub(super) fn plain_background(&mut self, color: &str, code: &str) -> Reply {
        if !self.parts.desktop.has_preferences() {
            return Reply::sorry(t!("everyday.i_dont_know_where_this_desktop"));
        }
        self.background(
            &t!("everyday.your_background_is_now", color = color),
            t!("everyday.the_desktop_didnt_take_that_color"),
            &[
                ("primary-color", &format!("'{code}'")),
                ("color-shading-type", "'solid'"),
                ("picture-options", "'none'"),
            ],
            Vec::new(),
        )
    }

    fn background(
        &mut self,
        says: &str,
        refused: &str,
        values: &[(&str, &str)],
        undo: Vec<String>,
    ) -> Reply {
        let schema = "org.gnome.desktop.background";
        let mut set = Vec::new();
        for (key, value) in values {
            let before = self.look_up(&format!("gsettings get {schema} {key}"));
            let wrote = self.run_quietly(&format!("gsettings set {schema} {key} {}", quote(value)));
            if !before.success() || !wrote.success() {
                return Reply::sorry(refused).details(wrote.stderr.trim().to_string());
            }
            set.push(Set {
                what: "background".to_string(),
                place: Place::Setting {
                    schema: schema.to_string(),
                    key: key.to_string(),
                },
                before: Some(before.stdout.trim().to_string()),
                after: (*value).to_string(),
            });
        }
        self.remember_change(says, "background".to_string(), set, undo)
            .in_a_word(t!("few_words.done"), "")
    }

    fn files_with(&mut self, words: &str, said: &str) -> Reply {
        let Some(folder) = self.folder(said) else {
            return Reply::missed(t!("everyday.i_cant_find_a_folder_called", said = said));
        };
        let out = self.run_quietly(&format!(
            "grep -rIilsF --exclude-dir='.*' -- {} {} | head -n 50",
            quote(words),
            quote(&folder.to_string_lossy())
        ));
        let shown = paths::friendly(&folder);
        let found: Vec<String> = out
            .stdout
            .lines()
            .map(|path| paths::friendly(Path::new(path)))
            .collect();
        let text = match found.len() {
            0 => {
                return Reply::say(t!(
                    "everyday.no_plain_text_file_in_says",
                    shown = shown,
                    words = words
                ))
                .choice(
                    t!("everyday.read_that_folder"),
                    format!("read my {said} folder"),
                )
            }
            1 => t!("everyday.one_file_in_says", shown = shown, words = words),
            50 => t!(
                "everyday.at_least_50_files_in_say",
                shown = shown,
                words = words
            ),
            n => t!(
                "everyday.files_in_say",
                count = n,
                shown = shown,
                words = words
            ),
        };
        found.iter().take(6).fold(Reply::say(text), |reply, path| {
            reply.choice(path.clone(), format!("open {path}"))
        })
    }

    fn how_many(&mut self, kind: Kind, said: Option<&str>) -> Reply {
        let folder = match said {
            Some(said) => match self.folder(said) {
                Some(folder) => folder,
                None => {
                    return Reply::missed(t!("everyday.i_cant_find_a_folder_called", said = said))
                }
            },
            None => self.parts.home.clone(),
        };
        let query = Query {
            kind: Some(kind),
            ..Query::default()
        };
        let mut found = find::search(&folder, &query, usize::MAX);
        let shown = paths::friendly(&folder);
        if found.is_empty() {
            return Reply::say(t!(
                "everyday.none_in_not_counting_hidden_folders",
                shown = shown
            ));
        }
        found.sort_by_key(|hit| std::cmp::Reverse(hit.changed));
        let newest = found.iter().take(5).map(|hit| paths::friendly(&hit.path));
        let reply = Reply::say(t!(
            "everyday.in_the_newest_ones",
            found = found.len(),
            shown = shown
        ));
        newest.fold(reply, |reply, path| {
            reply.choice(path.clone(), format!("open {path}"))
        })
    }

    fn most_memory(&mut self) -> Reply {
        let list = self.run_quietly("ps -eo comm:32,rss --no-headers");
        // A browser is many programs with one name, so they are added up.
        let mut sizes = std::collections::HashMap::<&str, u64>::new();
        for line in list.stdout.lines() {
            if let Some((name, size)) = line.trim().rsplit_once(char::is_whitespace) {
                *sizes.entry(name.trim()).or_default() += size.parse::<u64>().unwrap_or(0) * 1024;
            }
        }
        let mut sizes: Vec<(&str, u64)> = sizes.into_iter().collect();
        sizes.sort_by_key(|(name, size)| (std::cmp::Reverse(*size), *name));
        let Some((name, size)) = sizes.first() else {
            return Reply::sorry(t!("everyday.i_couldnt_see_whats_running"));
        };
        let lines: Vec<String> = sizes
            .iter()
            .take(8)
            .map(|(name, size)| format!("{:>8}  {name}", find::human_size(*size)))
            .collect();
        Reply::say(t!(
            "everyday.with_about",
            name = name,
            size = find::human_size(*size)
        ))
        .details(lines.join("\n"))
    }

    /// Follow the way out, one stretch at a time, and name the slow one.
    fn slow_network(&mut self, progress: OnProgress) -> Reply {
        let route = self.run_quietly("ip route show default");
        let after_word = |word: &str| {
            route
                .stdout
                .split_whitespace()
                .skip_while(|w| *w != word)
                .nth(1)
                .unwrap_or_default()
                .to_string()
        };
        let (router, card) = (after_word("via"), after_word("dev"));
        if card.is_empty() {
            return Reply::say(t!("everyday.it_isnt_slow_its_not_connected"))
                .choice(t!("everyday.wi_fi_settings"), "open wifi settings");
        }
        progress(Progress::Doing(t!("everyday.timing_the_connection").into()));
        let mut seen = Vec::new();
        let signal = self
            .run_quietly("nmcli -t -f IN-USE,SIGNAL device wifi list --rescan no 2>/dev/null")
            .stdout
            .lines()
            .find_map(|line| line.strip_prefix("*:")?.trim().parse::<u32>().ok());
        if let Some(signal) = signal {
            seen.push(t!("everyday.wi_fi_signal", signal = signal));
        }
        let mut time = |to: &str, name: &str| {
            let out = self.run_quietly(&format!("ping -c 5 -i 0.2 -W 1 -q {}", quote(to)));
            let found = ping_result(&out.stdout);
            seen.push(match found {
                Some((_, average)) if average.is_infinite() => {
                    t!("everyday.no_answer", name = name)
                }
                Some((lost, average)) => t!(
                    "everyday.ms_lost",
                    name = name,
                    average = format!("{:.0}", average),
                    lost = format!("{:.0}", lost)
                ),
                None => t!("everyday.couldnt_be_timed", name = name),
            });
            found
        };
        let near = (!router.is_empty())
            .then(|| time(&router, t!("everyday.to_the_router")))
            .flatten();
        let far = time("1.1.1.1", t!("everyday.to_the_internet"));
        let slow = |found: Option<(f64, f64)>, limit: f64| {
            found.is_some_and(|(lost, average)| {
                average.is_finite() && (average > limit || lost >= 20.0)
            })
        };
        let text = if signal.is_some_and(|s| s < 45) {
            t!("everyday.the_wi_fi_signal_is_weak").to_string()
        } else if slow(near, 40.0) {
            t!("everyday.the_slow_part_is_between_this").to_string()
        } else if slow(far, 150.0) {
            t!("everyday.your_side_is_fine_the_slow").to_string()
        } else {
            match far {
                Some((_, average)) if average.is_finite() => t!(
                    "everyday.the_connection_itself_is_quick_right",
                    average = format!("{:.0}", average)
                ),
                _ => t!("everyday.i_couldnt_time_the_way_to").to_string(),
            }
        };
        Reply::say(text).details(seen.join("\n")).choice(
            t!("everyday.whats_slowing_the_computer"),
            "why is my computer slow",
        )
    }

    fn updates(&mut self) -> Reply {
        self.what_waits()
    }

    fn days_until(&mut self, said: &str) -> Reply {
        let today = Local::now().date_naive();
        // "my birthday" is something they may have told me.
        let known = || {
            let what = said.strip_prefix("my ")?;
            day_within(&self.learned.recall(&format!("when is my {what}"))?, today)
        };
        let Some(day) = day_named(said, today).or_else(known) else {
            return Reply::say(t!("everyday.i_dont_know_when_is_tell", said = yours(said)));
        };
        let days = (day - today).num_days();
        let date = day.format("%A, %B %-d");
        Reply::say(match days {
            0 => t!("everyday.thats_today").to_string(),
            1 => t!("everyday.one_day_its_tomorrow", date = date),
            n if n < 0 => t!("everyday.that_was_days_ago_on", count = -n, date = date),
            n => t!("everyday.days_its_on", count = n, date = date),
        })
    }

    /// Only who lost something hears where else it can be.
    pub(super) fn show_trash(&mut self, lost: bool) -> Reply {
        let all = thrown_away(&self.parts.home);
        if all.is_empty() {
            return Reply::say(match lost {
                true => t!("everyday.the_trash_is_empty_if_it"),
                false => t!("everyday.the_trash_is_empty"),
            });
        }
        let name = |t: &Thrown| {
            t.was
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let text = if all.len() == 1 {
            t!("everyday.theres_one_thing_in_the_trash").to_string()
        } else {
            t!("everyday.things_in_the_trash_newest_first", all = all.len())
        };
        all.iter().take(6).fold(Reply::say(text), |reply, thrown| {
            reply.choice(
                t!(
                    "everyday.from",
                    thrown = name(thrown),
                    was = folder_of(&thrown.was)
                ),
                format!("put back {} from the trash", name(thrown)),
            )
        })
    }

    fn put_back_from_trash(&mut self, name: &str) -> Reply {
        let wanted = name.trim_start_matches("the ").to_lowercase();
        let found = thrown_away(&self.parts.home).into_iter().find(|t| {
            t.was
                .file_name()
                .is_some_and(|n| n.to_string_lossy().to_lowercase() == wanted)
        });
        let Some(thrown) = found else {
            return Reply::missed(t!("everyday.i_dont_see_in_the_trash", name = name));
        };
        let shown = paths::friendly(&thrown.was);
        if thrown.was.exists() {
            return Reply::sorry(t!("everyday.theres_a_newer_in_its_place", shown = shown));
        }
        // By hand, because gio needs a running desktop for this.
        let trash = self.parts.home.join(".local/share/Trash");
        let at = |part: &str, ending: &str| {
            quote(
                &trash
                    .join(part)
                    .join(format!("{}{ending}", thrown.id))
                    .to_string_lossy(),
            )
        };
        let parent = thrown.was.parent().unwrap_or(&self.parts.home);
        let outcome = self.run_quietly(&format!(
            "mkdir -p -- {} && mv -n -- {} {} && rm -f -- {}",
            quote(&parent.to_string_lossy()),
            at("files", ""),
            quote(&thrown.was.to_string_lossy()),
            at("info", ".trashinfo"),
        ));
        if !outcome.success() || !thrown.was.exists() {
            return Reply::sorry(t!("everyday.i_couldnt_put_back", shown = shown))
                .details(outcome.stderr.trim().to_string());
        }
        let undo = format!("gio trash -- {}", quote(&thrown.was.to_string_lossy()));
        self.remember_change(
            &t!("everyday.is_back_where_it_was", shown = shown),
            format!("put {shown} back from the trash"),
            Vec::new(),
            vec![undo],
        )
        .choice(t!("everyday.open_it"), format!("open {shown}"))
    }

    fn last_file(&mut self) -> Reply {
        let query = Query {
            changed_since: SystemTime::now().checked_sub(Duration::from_secs(60 * 86_400)),
            ..Query::default()
        };
        let newest = find::search(&self.parts.home, &query, 200)
            .into_iter()
            .filter(|hit| !hit.is_folder)
            .max_by_key(|hit| hit.changed);
        match newest {
            Some(hit) => {
                self.launch_target(&paths::friendly(&hit.path), &hit.path.to_string_lossy())
            }
            None => Reply::say(t!("everyday.i_dont_see_a_file_that")),
        }
    }

    /// A dated zip of a folder, next to it.
    fn back_up(&mut self, session: &mut Session, said: &str, progress: OnProgress) -> Reply {
        let Some(folder) = self.folder(said) else {
            return Reply::missed(t!("everyday.i_cant_find_a_folder_called", said = said));
        };
        let name = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if folder == self.parts.home || name.is_empty() {
            return Reply::sorry(t!("everyday.thats_everything_you_have_and_it"));
        }
        let day = Local::now().format("%Y-%m-%d");
        let target = folder.with_file_name(t!("everyday.zip", name = name, day = day));
        let (from, to) = (paths::friendly(&folder), paths::friendly(&target));
        if target.exists() {
            return Reply::say(t!("everyday.theres_one_from_today_already", to = to));
        }
        let packed = quote(&target.to_string_lossy());
        let plan = Plan::new(
            t!("everyday.pack_into", from = from, to = to),
            vec![format!(
                "python3 -m zipfile -c {packed} {}",
                quote(&folder.to_string_lossy())
            )],
        )
        .with_undo(
            t!(
                "everyday.is_packed_into_for_real_safety",
                from = from,
                to = to
            ),
            vec![format!("gio trash -- {packed}")],
        );
        self.propose(session, plan, progress)
    }

    fn what_you_did(&mut self, from: i64, to: i64, name: &str) -> Reply {
        let today = Local::now().date_naive();
        let (first, last) = (
            today - chrono::Duration::days(from),
            today - chrono::Duration::days(to),
        );
        let then = |day: NaiveDate| first <= day && day <= last;
        let day = first;
        let on_that_day =
            |time: SystemTime| then(chrono::DateTime::<Local>::from(time).date_naive());
        let start = Local
            .from_local_datetime(&day.and_time(NaiveTime::MIN))
            .earliest()
            .map(SystemTime::from);
        let query = Query {
            changed_since: start,
            ..Query::default()
        };
        let mut files: Vec<_> = find::search(&self.parts.home, &query, 400)
            .into_iter()
            .filter(|hit| !hit.is_folder && on_that_day(hit.changed))
            .collect();
        files.sort_by_key(|hit| std::cmp::Reverse(hit.changed));
        let changes: Vec<String> = self
            .parts
            .undo
            .all()
            .into_iter()
            .filter(|c| then(c.when.date_naive()) && !c.undone && !c.about.is_empty())
            .map(|c| format!("I {}.", c.about))
            .collect();
        if files.is_empty() && changes.is_empty() {
            return Reply::say(t!("everyday.i_dont_see_any_files_from", name = name));
        }
        let text = match files.len() {
            0 => t!("everyday.no_files_from_but_you_had", name = name),
            1 => t!("everyday.you_worked_on_one_file", name = name),
            n if n >= 400 => t!("everyday.you_worked_on_a_lot_of", name = name),
            n => t!("everyday.you_worked_on_files", count = n, name = name),
        };
        let mut reply = Reply::say(text);
        for hit in files.iter().take(5) {
            let shown = paths::friendly(&hit.path);
            reply = reply.choice(shown.clone(), format!("open {shown}"));
        }
        if changes.is_empty() {
            reply
        } else {
            reply.details(changes.join("\n"))
        }
    }

    // -- lists ------------------------------------------------------------

    pub(super) fn list_path(&self, list: &str) -> PathBuf {
        self.known_folder("documents")
            .unwrap_or_else(|| self.parts.home.clone())
            .join(t!("everyday.list_txt", list = list))
    }

    /// Write a list, with an undo that only works while nobody else has
    /// changed it.
    pub(super) fn write_list(
        &mut self,
        path: &Path,
        before: Option<&str>,
        now: &str,
        says: &str,
    ) -> Reply {
        if let Some(no) = self.shut_out(path, false) {
            return no;
        }
        let wrote = match before {
            Some(_) => crate::core::keep::write(path, now),
            None => write_new(path, now),
        };
        if let Err(e) = wrote {
            return Reply::sorry(t!("everyday.i_couldnt_write_the_list", e = e));
        }
        let file = quote(&path.to_string_lossy());
        let undo = match before {
            Some(before) => format!(
                "test \"$(cat {file})\" = {} && printf %s {} > {file}",
                quote(now.trim_end()),
                quote(before)
            ),
            None => format!("gio trash -- {file}"),
        };
        let shown = paths::friendly(path);
        self.remember_change(says, format!("changed {shown}"), Vec::new(), vec![undo])
            .details(now.trim_end().to_string())
    }

    // -- tidying ----------------------------------------------------------

    /// Another ending for many files at once. Only the name changes.
    fn new_ending(
        &mut self,
        session: &mut Session,
        from: &str,
        to: &str,
        said: Option<&str>,
        progress: OnProgress,
    ) -> Reply {
        let folder = match said {
            Some(said) => match self.folder(said) {
                Some(folder) => folder,
                None => {
                    return Reply::missed(t!("everyday.i_cant_find_a_folder_called", said = said))
                }
            },
            None => self.cwd(session),
        };
        let shown = paths::friendly(&folder);
        let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(from))
            })
            .collect();
        files.sort();
        let all = files.len();
        files.retain(|path| !path.with_extension(to).exists());
        if files.is_empty() {
            return Reply::say(if all == 0 {
                t!("everyday.there_are_no_files_in", from = from, shown = shown)
            } else {
                t!("everyday.the_names_they_would_get_are", shown = shown)
            });
        }
        let turn = |a: &Path, b: &Path| {
            format!(
                "mv -n -- {} {}",
                quote(&a.to_string_lossy()),
                quote(&b.to_string_lossy())
            )
        };
        let forward: Vec<String> = files
            .iter()
            .map(|path| turn(path, &path.with_extension(to)))
            .collect();
        let back: Vec<String> = files
            .iter()
            .map(|path| turn(&path.with_extension(to), path))
            .collect();
        let join = |all: Vec<String>| all.chunks(100).map(|c| c.join(" && ")).collect::<Vec<_>>();
        let mut summary = t!(
            "everyday.rename_in_from_to",
            count = files.len(),
            shown = shown,
            from = from,
            to = to
        );
        if files.len() < all {
            summary += &format!(", leaving {} whose new name is taken", all - files.len());
        }
        let done = summary.replacen("Rename", "Renamed", 1) + ".";
        let mut plan = Plan::new(summary, join(forward)).with_undo(done, join(back));
        plan.show_first = all > MANY_FILES;
        self.propose(session, plan, progress)
    }

    /// Loose files into folders by what they are. Folders stay where they are.
    fn tidy(&mut self, session: &mut Session, said: &str, progress: OnProgress) -> Reply {
        let mine = |folder: &PathBuf| folder.starts_with(&self.parts.home);
        let found = self.known_folder(said).or_else(|| self.folder(said));
        let Some(folder) = found.filter(mine) else {
            return Reply::sorry(t!("everyday.i_cant_find_your", said = said));
        };
        let shown = paths::friendly(&folder);
        let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| !name.to_string_lossy().starts_with('.'))
            })
            .collect();
        files.sort();
        let (mut forward, mut back, mut made) = (Vec::new(), Vec::new(), Vec::new());
        let mut said_of = Vec::new();
        let mut moved = 0;
        for kind in KINDS {
            let target = folder.join(folder_for(*kind));
            // Each file goes to one place: a PDF is also a document.
            let (these, rest): (Vec<PathBuf>, Vec<PathBuf>) = files.into_iter().partition(|path| {
                kind.fits(path)
                    && path
                        .file_name()
                        .is_some_and(|name| !target.join(name).exists())
            });
            files = rest;
            if these.is_empty() || (target.exists() && !target.is_dir()) {
                continue;
            }
            let to = quote(&target.to_string_lossy());
            if !target.exists() {
                forward.push(format!("mkdir -- {to}"));
                made.push(format!("rmdir -- {to}"));
            }
            for part in these.chunks(200) {
                let names: Vec<String> = part.iter().map(|p| quote(&p.to_string_lossy())).collect();
                forward.push(format!("mv -n -t {to} -- {}", names.join(" ")));
                let there: Vec<String> = part
                    .iter()
                    .filter_map(|p| p.file_name())
                    .map(|name| quote(&target.join(name).to_string_lossy()))
                    .collect();
                back.push(format!(
                    "mv -n -t {} -- {}",
                    quote(&folder.to_string_lossy()),
                    there.join(" ")
                ));
            }
            moved += these.len();
            said_of.push(t!(
                "everyday.to",
                these = these.len(),
                kind = folder_for(*kind)
            ));
        }
        if moved == 0 {
            return Reply::say(t!("everyday.has_nothing_loose_that_i_can", shown = shown));
        }
        back.extend(made);
        let summary = t!(
            "everyday.sort_in",
            count = moved,
            shown = shown,
            said_of = together(&said_of)
        );
        let done = summary.replacen("Sort", "Sorted", 1) + ".";
        let mut plan = Plan::new(summary, forward).with_undo(done, back);
        plan.show_first = moved > MANY_FILES;
        let reply = self.propose(session, plan, progress);
        if reply.ok && !reply.asks {
            reply.choice(t!("everyday.open_it"), format!("open {shown}"))
        } else {
            reply
        }
    }
}

/// Write a file only where there is none.
fn write_new(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(text.as_bytes())
}

/// Text as it has to be inside a web or file address.
pub(super) fn for_an_address(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b if b.is_ascii_alphanumeric() || b"-._~".contains(&b) => (b as char).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

fn folder_of(path: &Path) -> String {
    path.parent().map(paths::friendly).unwrap_or_default()
}

pub(super) fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + letters.as_str())
        .unwrap_or_default()
}

/// "my trip" back as "your trip".
fn yours(said: &str) -> String {
    said.strip_prefix("my ")
        .map_or_else(|| said.to_string(), |rest| format!("your {rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn converted(text: &str) -> Option<String> {
        convert(&words(text))
    }

    /// Whatever words stand around it, and nothing that isn't about a day.
    #[test]
    fn a_day_is_known_however_it_is_asked() {
        let today = NaiveDate::from_ymd_opt(2026, 5, 4).unwrap();
        let asked = |said: &str| the_day_they_ask(said, today).map(|day| day.to_string());
        for (said, day) in [
            ("what date is it today", "2026-05-04"),
            ("what day do we have today", "2026-05-04"),
            ("tell me the date please", "2026-05-04"),
            ("what is the date next wednesday", "2026-05-06"),
            ("which day is christmas", "2026-12-25"),
            ("what day is valentine's day", "2027-02-14"),
            ("what day does july 4 fall on", "2026-07-04"),
            ("what's the date tomorrow", "2026-05-05"),
        ] {
            assert_eq!(asked(said).as_deref(), Some(day), "{said}");
        }
        for said in [
            "what day is garbage day",
            "what is the release date of the new kernel",
            "what is it",
            "what did i do today",
            "date night ideas for friday",
            "what's the day of the dead",
            "which day did i install vlc",
        ] {
            assert_eq!(asked(said), None, "{said}");
        }
    }

    #[test]
    fn units() {
        for (said, expected) in [
            ("convert 5 miles to km", "5 miles is 8.05 kilometers."),
            ("how many km is 5 miles?", "5 miles is 8.05 kilometers."),
            (
                "what's 70 f in c",
                "70 degrees Fahrenheit is 21.11 degrees Celsius.",
            ),
            ("how many ounces in a pound", "1 pound is 16 ounces."),
            ("2 cups in ml", "2 cups is 473.2 milliliters."),
        ] {
            assert_eq!(converted(said).as_deref(), Some(expected), "{said}");
        }
        for other in [
            "convert notes.txt to pdf",
            "convert 5 miles to kg",
            "how many files in documents",
            "put 3 pictures in documents",
        ] {
            assert_eq!(converted(other), None, "{other}");
        }
    }

    #[test]
    fn days() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        let days = |said: &str| day_named(said, today).map(|d| (d - today).num_days());
        assert_eq!(days("christmas"), Some(2));
        assert_eq!(days("new year's"), Some(9));
        assert_eq!(days("friday"), Some(2));
        assert_eq!(days("march 3"), Some(70));
        assert_eq!(days("the 3rd of march"), Some(70));
        assert_eq!(days("december 1"), Some(343));
        assert_eq!(days("my birthday"), None);
        let within = day_within("Your birthday is March 3.", today).unwrap();
        assert_eq!((within - today).num_days(), 70);
    }

    #[test]
    fn times_elsewhere() {
        let zones = "#code\tplace\tzone\nJP\t+35\tAsia/Tokyo\nUS\t+40\tAmerica/New_York\nUS\t+41\tAmerica/Chicago\n";
        let countries = "#c\tname\nJP\tJapan\nUS\tUnited States\n";
        let one = |place: &str| match zone_of(place, zones, countries) {
            Some(Zone::One(zone)) => zone,
            Some(Zone::Several(cities)) => cities.join("|"),
            None => String::new(),
        };
        assert_eq!(one("tokyo"), "Asia/Tokyo");
        assert_eq!(one("japan"), "Asia/Tokyo");
        assert_eq!(one("new york"), "America/New_York");
        assert_eq!(one("mumbai"), "Asia/Kolkata");
        assert_eq!(one("the united states"), "New York|Chicago");
        assert_eq!(one("narnia"), "");
    }

    #[test]
    fn lists_in_plain_words() {
        let add = |list: &str, items: &[&str], new| {
            Some(Everyday::AddToList {
                list: list.into(),
                items: items.iter().map(|i| i.to_string()).collect(),
                new,
            })
        };
        assert_eq!(
            understand("add bread and some Oat Milk to my shopping list"),
            add("shopping", &["bread", "Oat Milk"], false)
        );
        assert_eq!(
            understand("can you please add milk, eggs and Rye Bread to my shopping list?"),
            add("shopping", &["milk", "eggs", "Rye Bread"], false)
        );
        assert_eq!(
            understand("put paint, brushes and tape on a new list called shed"),
            add("shed", &["paint", "brushes", "tape"], false)
        );
        assert_eq!(
            understand("make a list called garden"),
            add("garden", &[], true)
        );
        assert_eq!(
            understand("Make a shopping list with milk, eggs and bread."),
            add("shopping", &["milk", "eggs", "bread"], true)
        );
        assert_eq!(understand("make a to do list"), add("to-do", &[], true));
        assert_eq!(
            understand("take the milk off my shopping list"),
            Some(Everyday::OffTheList {
                list: "shopping".into(),
                item: "milk".into()
            })
        );
        assert_eq!(
            understand("what's on my grocery list?"),
            Some(Everyday::ShowList("shopping".into()))
        );
        for other in [
            "make a list of my files",
            "make a packing list for norway",
            "add a folder to my documents",
            "show my files",
            "open my downloads",
            "put the report in my documents",
            "remove the dock from my screen",
        ] {
            assert_eq!(understand(other), None, "{other}");
        }
    }

    #[test]
    fn other_ways_to_say_it() {
        for (said, means) in [
            ("It's too bright!", "dim the screen"),
            (
                "set a timer for 5 minutes",
                "remind me in 5 minutes that your timer is up",
            ),
            ("wake me up at 7", "remind me at 7am to wake up"),
            (
                "wake me at 6:30 tomorrow",
                "remind me at 6:30am tomorrow to wake up",
            ),
            ("set an alarm for 9 pm", "remind me at 9 pm to wake up"),
        ] {
            assert_eq!(reword(said).as_deref(), Some(means), "{said}");
        }
        assert_eq!(reword("open the timer app"), None);
    }

    #[test]
    fn a_new_ending_for_many_files() {
        let ask = |from: &str, to: &str, folder: Option<&str>| {
            Some(Everyday::NewEnding {
                from: from.into(),
                to: to.into(),
                folder: folder.map(str::to_string),
            })
        };
        assert_eq!(
            understand("rename all the txt files in Documents to md"),
            ask("txt", "md", Some("documents"))
        );
        assert_eq!(
            understand("change all .jpeg files to .jpg"),
            ask("jpeg", "jpg", None)
        );
        for other in [
            "rename notes.txt to old.txt",
            "rename all the photos in pictures to the date they were taken",
            "change all my settings to dark",
            "rename my files to something nicer",
        ] {
            assert_eq!(understand(other), None, "{other}");
        }
    }

    #[test]
    fn the_web_and_the_background() {
        let web = |words: &str, google| {
            Some(Everyday::WebSearch {
                words: words.into(),
                google,
            })
        };
        assert_eq!(understand("google pasta & wine"), web("pasta & wine", true));
        assert_eq!(understand("look up pasta online"), web("pasta", false));
        assert_eq!(for_an_address("pasta & wine"), "pasta%20%26%20wine");
        for (said, picture) in [
            ("set my background to Beach Day.jpg", "Beach Day.jpg"),
            (
                "use ~/Pictures/cat.png as my wallpaper",
                "~/Pictures/cat.png",
            ),
        ] {
            assert_eq!(
                understand(said),
                Some(Everyday::Wallpaper(picture.into())),
                "{said}"
            );
        }
        for other in [
            "change my wallpaper",
            "search my files for taxes",
            "find the pdf about taxes",
            "call me sam",
            "text files in documents",
            "is my computer ok",
        ] {
            assert_eq!(understand(other), None, "{other}");
        }
    }

    #[test]
    fn days_and_backups() {
        let wednesday = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        assert_eq!(
            what_i_did("which of my files did i change last week", wednesday),
            Some(Everyday::WhatIDid(9, 3, "last week"))
        );
        assert_eq!(
            understand("make a backup of my Documents folder with the date in its name"),
            Some(Everyday::BackUp("documents".into()))
        );
        assert_eq!(understand("back up my documents to the usb stick"), None);
    }

    #[test]
    fn reads_what_ping_says() {
        let good =
            "PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.\n\n--- 1.1.1.1 ping statistics ---\n\
                    5 packets transmitted, 5 received, 0% packet loss, time 804ms\n\
                    rtt min/avg/max/mdev = 9.1/12.5/20.0/1.2 ms\n";
        assert_eq!(ping_result(good), Some((0.0, 12.5)));
        let none = "--- 1.1.1.1 ping statistics ---\n\
                    5 packets transmitted, 0 received, 100% packet loss, time 804ms\n";
        assert_eq!(ping_result(none), Some((100.0, f64::INFINITY)));
        assert_eq!(ping_result("ping: not found"), None);
        for said in [
            "why is my wifi so slow?",
            "find out why my wifi is slow",
            "the internet is slow",
        ] {
            assert_eq!(understand(said), Some(Everyday::WhyIsItSlow), "{said}");
        }
        for other in ["why is my computer slow", "is slow wifi bad", "slow down"] {
            assert_eq!(understand(other), None, "{other}");
        }
    }

    #[test]
    fn files_that_say_something() {
        for said in [
            "which files in Documents have the word budget in them",
            "find files with budget in my documents folder",
            "what files in my documents mention budget?",
        ] {
            assert_eq!(
                understand(said),
                Some(Everyday::FilesWith {
                    words: "budget".into(),
                    folder: "documents".into()
                }),
                "{said}"
            );
        }
        for other in [
            "which files did i change today and why",
            "find files about taxes",
            "what files have changed",
        ] {
            assert_eq!(understand(other), None, "{other}");
        }
    }

    #[test]
    fn counting() {
        for (said, kind, folder) in [
            ("count how many pdfs i have", Kind::Pdf, None),
            (
                "how many photos are in my downloads?",
                Kind::Picture,
                Some("downloads"),
            ),
            (
                "how many folders are there in documents",
                Kind::Folder,
                Some("documents"),
            ),
        ] {
            assert_eq!(
                understand(said),
                Some(Everyday::HowMany(kind, folder.map(str::to_string))),
                "{said}"
            );
        }
        for other in [
            "how many people live in france",
            "count the words in notes.txt",
        ] {
            assert_eq!(understand(other), None, "{other}");
        }
    }

    #[test]
    fn chance_stays_in_its_range() {
        for _ in 0..50 {
            let said = chance(&words("pick a number between 3 and 5")).unwrap();
            assert!(["3.", "4.", "5."].contains(&said.as_str()), "{said}");
        }
        assert_eq!(chance(&words("pick a number between 5 and 3")), None);
    }

    #[test]
    fn names_from_the_trash_are_read_as_written() {
        assert_eq!(
            decoded("/home/a/My%20Notes%C3%A9.txt"),
            "/home/a/My Notesé.txt"
        );
        assert_eq!(decoded("100%"), "100%");
    }
}
