//! What someone most likely means, picked from what I can do.
//!
//! A small model is slow and unsure when it has to say in its own words what
//! was asked. It is quick and good at picking one of a few. So the requests
//! that lie closest in meaning are found first, which takes a moment, and the
//! model only says which of them it is, or none. How this person said things
//! before is on the list too, so it gets better with them.

use crate::core::lang;
use crate::t;
use std::collections::HashMap;

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use serde_json::json;

use super::about;
use super::brain::{json_in, Carries, Question, Task};
use super::did_that;
use super::engine::{
    asks_how, asks_how_it_is, asks_what_was, is_about_the_computer, is_writing, Assistant,
    OnProgress, Session,
};
use super::my_data::{self, Wants, What};
use super::reply::Reply;
use super::sense;
use super::sure;
use super::work::Job;
use super::Progress;
use crate::core::ai_router::LlmChatMessage;
use crate::core::desktop::preferences;
use crate::core::text::is_typo_of;

/// One request for each thing I can do. What stands in braces is an example,
/// and what they said goes there. In brackets it is also the likeliest.
const REQUESTS: &[&str] = &[
    "make the volume quieter",
    "make the volume louder",
    "mute the sound",
    "unmute the sound",
    "make the screen darker",
    "make the screen brighter",
    "make the text bigger",
    "make the text smaller",
    "make everything on the screen bigger",
    "make everything on the screen smaller",
    "make everything dark",
    "make everything light",
    "turn on night light",
    "turn off night light",
    "turn wifi on",
    "turn wifi off",
    "turn bluetooth on",
    "turn bluetooth off",
    "turn on do not disturb",
    "turn off do not disturb",
    "lock the screen",
    "log out",
    "shut down the computer",
    "restart the computer",
    "put the computer to sleep",
    "take a screenshot",
    "hide the clock",
    "show the clock",
    "put the dock at the bottom",
    "put the dock on the left",
    "put the dock on the right",
    "hide the dock",
    "show the dock",
    "center the dock icons",
    "hide the top bar",
    "show the top bar",
    "open the wallpaper settings",
    "hide everything",
    "go back to the normal desktop",
    "make the mouse faster",
    "make the mouse slower",
    "make the pointer bigger",
    "turn on the screen reader",
    "turn on the magnifier",
    "show the on-screen keyboard",
    "turn animations off",
    "show the battery percentage",
    "how much battery is left",
    "open settings",
    "open the terminal",
    "open the browser",
    "open my files",
    "open {wikipedia} in the browser",
    "search the web for {pancakes}",
    "open my [downloads] folder",
    "find my {resume}",
    "show my newest file",
    "tidy up my [downloads]",
    "what's in my [documents] folder",
    "make a folder called {Trips}",
    "make a new text file",
    "what is in the trash",
    "empty the trash",
    "undo that",
    "what's taking up space?",
    "how much disk space is left",
    "free up some disk space",
    "how is my computer doing",
    "why is the computer slow",
    "why is my internet slow",
    "what went wrong?",
    "update everything",
    "check for updates",
    "install {vlc}",
    "what apps do I have",
    "clean up my computer",
    "back up my files",
    "set a timer for {20 minutes}",
    "remind me to {call mom} at {5 pm}",
    "show my reminders",
    "read more at once",
    "talk less",
    "say more after a change",
    "read the usual amount at once",
    "make a new desktop",
    "make a new desktop to the left",
    "make a new desktop called {school}",
    "rename this desktop to {school}",
    "close this desktop",
    "list my desktops",
    "open {firefox} on another desktop",
    "what time is it",
    "what time is it in {tokyo}",
    "what's the date today",
    "what's the weather",
    "what's the weather in {denver}",
    "how many days until {christmas}",
    "add {bread} to my shopping list",
    "show my shopping list",
    "show my lists",
    "don't let me forget to {buy stamps}",
    "what do I have to do today",
    "what are you working on?",
    "what did you do while I was gone?",
    "play {low tide}",
    "play music",
    "pause the music",
    "next song",
    "previous song",
    "what can you play?",
    "change my default browser",
    "start {spotify} when I log in",
    "open {slack and my mail} when I sign in",
    "what starts by itself?",
    "mute my microphone",
    "what windows are open",
    "close this window",
    "minimize everything",
    "snap to the right",
    "snap to the left",
    "show all chats",
    "start a new chat",
    "start a private chat",
    "delete this chat",
    "copy that",
    "what do you know about me?",
    "what do you store about me?",
    "what frustrated me lately?",
    "what can you do?",
    "speak out loud",
    "be quiet",
];

pub(super) fn requests() -> impl Iterator<Item = &'static str> {
    REQUESTS.iter().copied()
}

/// Below this, talk is as likely as a request.
const CLOSE: f32 = 0.54;
/// From here on, a question is about something this computer can look up.
const ABOUT_HERE: f32 = 0.65;
/// Below this, a model that wants to change something asks first.
pub(super) const NEAR_ENOUGH: f32 = 0.5;
/// From here on, a question is about what TalkOS sees or keeps. Of the ordinary
/// requests of made-up people 1 in 100 comes this close, and of their
/// questions about their data 9 in 10.
const ABOUT_DATA: f32 = 0.63;
/// From here on, a question is about TalkOS or Paco.
const ABOUT_HIM: f32 = 0.66;
/// What follows the code says more than a principle that lies as near. With
/// this, 53 of 58 questions of made-up people have their fact among the first
/// six, and 40 without.
const HOW_FIRST: f32 = 0.08;
const SHOWN: usize = 12;
const LONGEST: usize = 45;

/// What was found, and how sure that is.
pub(super) enum Near {
    /// The closest in meaning, and the model picked it too.
    Sure(String),
    /// Only one of them says so.
    Maybe(String),
    /// Something to look up on this computer, in the place with this title.
    Look(&'static str),
    /// A question about what TalkOS sees or keeps.
    Data(What, Wants),
    /// A question that the canon answers.
    Canon,
}

/// The model that read the texts which every TalkOS has, when it was built.
/// Reading them all the first time someone asks something takes a slow
/// computer most of a minute. Another model reads for itself.
const READ_BY: &str = "nomic-embed-text";

/// A text and its meaning on each line. When the texts change, a test says so,
/// and `write_what_was_read` makes this file again.
fn read_before() -> impl Iterator<Item = (String, Vec<f32>)> {
    include_str!("near_meanings.txt")
        .lines()
        .filter_map(|line| {
            let (text, numbers) = line.split_once('\t')?;
            let numbers = BASE64.decode(numbers).ok()?;
            let numbers = numbers.iter().map(|b| f32::from(*b as i8)).collect();
            Some((text.to_string(), numbers))
        })
}

/// A request, and how it is said in the language that is spoken now.
pub(super) fn in_any_words(request: &'static str) -> impl Iterator<Item = &'static str> {
    std::iter::once(request).chain(lang::other_ways(request).iter().map(String::as_str))
}

/// The texts that were read before, by what they say.
#[derive(Default)]
pub(super) struct Meanings(HashMap<String, Vec<f32>>);

fn without_braces(request: &str) -> String {
    request.replace(['{', '}', '[', ']'], "")
}

fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let long = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
    dot / (long(a) * long(b)).max(f32::EPSILON)
}

/// What stands open in a request: where it is, and whether the example will
/// do when nothing better was said.
fn open_place(request: &str) -> Option<(std::ops::RangeInclusive<usize>, bool)> {
    let from = request.find(['{', '['])?;
    let to = request[from..].find(['}', ']'])? + from;
    Some((from..=to, request[from..].starts_with('[')))
}

/// Their own words for one place, without what belongs to the request itself.
/// Only what they really said may go there.
fn theirs(word: &str, request: &str, said: &str) -> Option<String> {
    let there = plain_words(said);
    let frame = plain_words(&open_place(request).map_or(String::new(), |(at, _)| {
        format!("{} {}", &request[..*at.start()], &request[at.end() + 1..])
    }));
    let mut words: Vec<&str> = word.split_whitespace().collect();
    let of_frame = |w: &&str| plain_words(w).iter().all(|w| frame.contains(w));
    while words.first().is_some_and(of_frame) {
        words.remove(0);
    }
    while words.last().is_some_and(of_frame) {
        words.pop();
    }
    let said_so = words
        .iter()
        .flat_map(|w| plain_words(w))
        .all(|w| there.iter().any(|t| *t == w || is_typo_of(t, &w)));
    (said_so && !words.is_empty()).then(|| words.join(" "))
}

/// "What is swap", "how does a firewall work": about such things, not about
/// the one here.
fn asks_in_general(text: &str) -> bool {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let here = ["this", "my", "here", "the", "i", "our"];
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .collect();
    let no_one_here = !words.iter().any(|w| here.contains(w));
    let begins = |starts: &[&str]| starts.iter().any(|s| low.starts_with(s));
    begins(&[
        "what does ",
        "what do ",
        "how do ",
        "how does ",
        "why ",
        "explain ",
        "who invented ",
        "what is a ",
        "what is an ",
        "what's a ",
        "what's an ",
        "whats a ",
        "whats an ",
        "what are ",
    ]) || (no_one_here && begins(&["what is ", "what's ", "whats "]))
}

/// The facts whose ways lie closest, each once.
fn closest_facts(
    own: &[f32],
    ways: &[about::Way],
    read: &HashMap<String, Vec<f32>>,
) -> Vec<String> {
    let mut order: Vec<(f32, &String)> = ways
        .iter()
        .filter_map(|way| {
            let near = likeness(own, read.get(&way.text)?);
            Some((near + if way.how { HOW_FIRST } else { 0.0 }, &way.fact))
        })
        .collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut facts: Vec<String> = Vec::new();
    for (_, fact) in order {
        if facts.len() < about::FACTS && !facts.contains(fact) {
            facts.push(fact.clone());
        }
    }
    facts
}

/// Whether it sounds like a question at all.
fn is_asked(text: &str) -> bool {
    let first = text.split_whitespace().next().unwrap_or_default();
    let first = first.to_lowercase().replace('\u{2019}', "'");
    let asking = [
        "who", "what", "when", "where", "how", "why", "which", "can", "could", "do", "does", "is",
        "are", "and", "so", "for", "will", "would",
    ];
    text.contains('?') || asking.contains(&first.trim_end_matches("'s"))
}

fn starts_a_question(text: &str) -> bool {
    let first = text.split_whitespace().next().unwrap_or_default();
    let first = first.to_lowercase().replace('\u{2019}', "'");
    let wh = ["what", "when", "where", "how"];
    asks_how_it_is(text) || wh.contains(&first.trim_end_matches("'s"))
}

fn plain_words(text: &str) -> Vec<String> {
    crate::core::files::media::plain(text)
}

impl Assistant {
    /// The request closest to these words, if any is close.
    pub(super) fn nearest(&mut self, text: &str, progress: OnProgress) -> Option<Near> {
        let count = text.split_whitespace().count();
        if count == 0 || count > LONGEST || is_writing(text) {
            return None;
        }
        // What they said before, and what it stood for.
        let mut all: Vec<(String, String)> = REQUESTS
            .iter()
            .flat_map(|r| in_any_words(r).map(|said| (without_braces(said), r.to_string())))
            .collect();
        // Those are theirs, so a model in the cloud doesn't get to see them.
        if self.brain.keeps_it_here() {
            all.extend(self.learned.said_and_meant());
        }
        let mut texts: Vec<String> = all.iter().map(|(said, _)| said.clone()).collect();
        texts.extend(super::machine::ways_to_ask().map(|(ask, _)| ask.to_string()));
        texts.extend(my_data::ways_to_ask().map(|(ask, _, _)| ask));
        let facts = self.ways_to_ask_the_canon(true);
        texts.extend(facts.iter().map(|way| way.text.clone()));
        texts.push(text.to_string());
        self.read_meanings(&texts)?;
        let own = self.meanings.0.get(text)?.clone();
        // What was only said now isn't kept, unless it is one of the ways.
        if !texts[..texts.len() - 1].iter().any(|t| t == text) {
            self.meanings.0.remove(text);
        }
        let mut order: Vec<(f32, usize)> = all
            .iter()
            .enumerate()
            .filter_map(|(i, (said, _))| Some((likeness(&own, self.meanings.0.get(said)?), i)))
            .collect();
        order.sort_by(|a, b| b.0.total_cmp(&a.0));
        let closest = order.first()?.0;
        let place = super::machine::ways_to_ask()
            .filter_map(|(ask, title)| Some((likeness(&own, self.meanings.0.get(ask)?), title)))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((near, title)) = place {
            let clearly = near >= ABOUT_HERE - 0.1 && near >= closest + 0.1;
            let about_here = near >= ABOUT_HERE || (clearly && starts_a_question(text));
            if about_here && near > closest && !asks_in_general(text) {
                return Some(Near::Look(title));
            }
        }
        let farthest = closest.max(place.map_or(0.0, |(near, _)| near));
        let fact = facts
            .iter()
            .filter_map(|way| Some(likeness(&own, self.meanings.0.get(&way.text)?)))
            .fold(0.0, f32::max);
        if let Some(asked) = self.about_data(&own, text, farthest.max(fact)) {
            return Some(asked);
        }
        if is_asked(text) && fact >= ABOUT_HIM && fact > farthest {
            return Some(Near::Canon);
        }
        if closest < CLOSE {
            return None;
        }
        // Each request once, however many ways lead to it.
        let mut shown: Vec<&String> = Vec::new();
        for (_, i) in &order {
            let request = &all[*i].1;
            if shown.len() < SHOWN && !shown.contains(&request) {
                shown.push(request);
            }
        }
        progress(Progress::Doing(
            t!("nearest.working_out_what_you_mean").into(),
        ));
        let list: Vec<String> = shown
            .iter()
            .enumerate()
            .map(|(i, request)| format!("{}. {}", i + 1, without_braces(request)))
            .collect();
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new(
                    "system",
                    "Someone tells their computer something in their own words. Below is what the computer can do. Pick the number of the one they mean. Pick 0 when none of these is what they mean, or when they only chat or ask something else.",
                ),
                LlmChatMessage::new("user", format!("They said: {text}\n\n{list}", text = text, list = list.join("\n"))),
            ],
            schema: Some(json!({
                "type": "object",
                "properties": {
                    "number": { "type": "integer", "minimum": 0, "maximum": shown.len() }
                },
                "required": ["number"]
            })),
            max_tokens: Some(20),
            ..Question::with(Carries::OnlyTheirWords)
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
        let choice = json_in(&answer.text);
        let second = shown.iter().enumerate().find(|(i, request)| {
            choice["number"].as_u64() != Some(*i as u64 + 1) && !request.contains(['{', '['])
        });
        let second = second.map(|(_, request)| request.to_string());
        self.next_best = second.filter(|next| !self.leaves_out_a_name(text, next));
        let number = usize::try_from(choice["number"].as_u64()?).ok()?;
        let request = shown.get(number.checked_sub(1)?)?;
        // The model only saw what can be done. For a question, something to
        // look up may be closer than what it picked.
        let picked = order.iter().find(|(_, i)| &all[*i].1 == *request);
        if let (Some((near, title)), Some((far, _))) = (place, picked) {
            if near > *far && starts_a_question(text) && !asks_in_general(text) {
                return Some(Near::Look(title));
            }
        }
        if did_that::only_shows_what_was_to_be_done(text, request) {
            return None;
        }
        let request = request.to_string();
        let (whole, guessed) = self.in_their_words(&request, text)?;
        Some(match number {
            1 if !guessed => Near::Sure(whole),
            _ => Near::Maybe(whole),
        })
    }

    /// The same, when it is known that they ask about TalkOS.
    pub(super) fn data_near(&mut self, text: &str) -> Option<Near> {
        let facts = self.ways_to_ask_the_canon(true);
        let mut texts: Vec<String> = my_data::ways_to_ask().map(|(ask, _, _)| ask).collect();
        texts.extend(facts.iter().map(|way| way.text.clone()));
        // "Others can read my messages while it's locked" is a setting.
        let settings = || preferences::tellings().map(|(_, said)| said);
        texts.extend(settings().map(str::to_string));
        texts.push(text.to_string());
        self.read_meanings(&texts)?;
        let own = self.meanings.0.get(text)?.clone();
        if !texts[..texts.len() - 1].iter().any(|t| t == text) {
            self.meanings.0.remove(text);
        }
        let fact = facts
            .iter()
            .map(|way| way.text.as_str())
            .chain(settings())
            .filter_map(|text| Some(likeness(&own, self.meanings.0.get(text)?)))
            .fold(0.0, f32::max);
        self.about_data(&own, text, fact)
    }

    /// A question about what TalkOS sees or keeps, when that is closer than
    /// anything else.
    fn about_data(&self, own: &[f32], text: &str, others: f32) -> Option<Near> {
        let asks = is_asked(text);
        let short = text.split_whitespace().count() <= 14;
        let before = self.data_before.filter(|_| short);
        let (near, what, wants) = my_data::ways_to_ask()
            .filter_map(|(ask, what, wants)| {
                Some((
                    likeness(own, self.meanings.0.get(&ask)?),
                    what.or(before)?,
                    wants,
                ))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))?;
        let wants = match wants {
            Wants::Sees if my_data::is_about_others(text) => Wants::Who,
            wants => wants,
        };
        (asks && near >= ABOUT_DATA && near > others).then_some(Near::Data(what, wants))
    }

    /// What leads to the facts of both canons. For the question whether it is
    /// about them at all, only other questions count.
    fn ways_to_ask_the_canon(&self, only_asks: bool) -> Vec<about::Way> {
        let character = self.parts.memory.load_character_settings().ok();
        let character = character.and_then(|now| self.characters.get(&now.active_character));
        character.map_or(Vec::new(), |character| {
            let mut ways = about::ways(&self.canon, character.character_canon());
            ways.retain(|way| way.asks || !only_asks);
            ways
        })
    }

    /// The facts of the canon that lie closest to a question, the closest
    /// first.
    pub(super) fn facts_near(&mut self, text: &str) -> Vec<String> {
        let ways = self.ways_to_ask_the_canon(false);
        let mut texts: Vec<String> = ways.iter().map(|way| way.text.clone()).collect();
        texts.push(text.to_string());
        if self.read_meanings(&texts).is_none() {
            return Vec::new();
        }
        let Some(own) = self.meanings.0.get(text).cloned() else {
            return Vec::new();
        };
        if !ways.iter().any(|way| way.text == text) {
            self.meanings.0.remove(text);
        }
        closest_facts(&own, &ways, &self.meanings.0)
    }

    /// The request with what they said in place of the examples, and whether
    /// an example had to stay.
    fn in_their_words(&mut self, request: &str, text: &str) -> Option<(String, bool)> {
        let mut request = request.to_string();
        let mut guessed = false;
        while let Some((at, will_do)) = open_place(&request) {
            let example = without_braces(&request[at.clone()]);
            let question = Question {
                task: Task::Understand,
                messages: vec![
                    LlmChatMessage::new(
                        "system",
                        "Someone told their computer to do something. Which of their words say what goes in the blank? Copy only those words, or nothing when they didn't say it.",
                    ),
                    LlmChatMessage::new(
                        "user",
                        format!("They said: {text}\nFill in: {end}\nFor example: {example}", text = text, end = without_braces(&format!(
                                "{}____{}",
                                &request[..*at.start()],
                                &request[at.end() + 1..]
                            )), example = example),
                    ),
                ],
                schema: Some(json!({
                    "type": "object",
                    "properties": { "words": { "type": "string" } },
                    "required": ["words"]
                })),
                max_tokens: Some(40),
                ..Question::with(Carries::OnlyTheirWords)
            };
            let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
            let word = json_in(&answer.text);
            let word = theirs(word["words"].as_str().unwrap_or_default(), &request, text);
            let word = match word {
                Some(word) => word,
                None if will_do => {
                    guessed = true;
                    example
                }
                None => return None,
            };
            request.replace_range(at, &word);
        }
        Some((request, guessed))
    }

    /// Whether what a model made of it still lies near what was said. Without
    /// a way to tell, the model is believed.
    pub(super) fn lies_near(&mut self, text: &str, request: &str) -> bool {
        self.how_close(text, request)
            .is_none_or(|near| near >= NEAR_ENOUGH)
    }

    /// "Install updates by itself" is not much like "update from the folder".
    pub(super) fn is_much_like(&mut self, text: &str, request: &str) -> bool {
        const MUCH: f32 = 0.65;
        self.how_close(text, request)
            .is_none_or(|near| near >= MUCH)
    }

    /// How close the meanings of these two are. None without a way to tell.
    pub(super) fn how_close(&mut self, text: &str, request: &str) -> Option<f32> {
        let both = [text.to_string(), request.to_string()];
        self.read_meanings(&both)?;
        let known = |text: &String| self.meanings.0.get(text);
        let near = known(&both[0]).zip(known(&both[1]));
        let near = near.map(|(a, b)| likeness(a, b));
        // What they said isn't kept.
        self.meanings.0.remove(text);
        near
    }

    /// The settings that lie closest to it in meaning, closest first: "the
    /// evening screen is too orange" has no word of "night light". Only those
    /// that lie very close, or closer than what it was taken for.
    pub(super) fn settings_near(&mut self, text: &str, taken_for: &str) -> Vec<&'static str> {
        const CLOSE: f32 = 0.58;
        // As close as this it is worth a look, whatever it was taken for.
        const VERY_CLOSE: f32 = 0.75;
        const MOST: usize = 5;
        let theirs = [text.to_string(), taken_for.to_string()];
        let there = preferences::tellings().map(|(_, said)| said.to_string());
        let theirs = theirs.into_iter().filter(|text| !text.is_empty());
        let texts: Vec<String> = theirs.chain(there).collect();
        if self.read_meanings(&texts).is_none() {
            return Vec::new();
        }
        let known = |text: &str| self.meanings.0.get(text);
        let to = |said: &str| match (known(text), known(said)) {
            (Some(a), Some(b)) => likeness(a, b),
            _ => 0.0,
        };
        let least = match taken_for.is_empty() {
            true => CLOSE,
            false => CLOSE.max(to(taken_for).min(VERY_CLOSE)),
        };
        let mut best: Vec<(f32, &'static str)> = Vec::new();
        for (name, said) in preferences::tellings() {
            let near = to(said);
            match best.last_mut().filter(|(_, last)| *last == name) {
                Some(last) => last.0 = last.0.max(near),
                None => best.push((near, name)),
            }
        }
        best.retain(|(near, _)| *near > least);
        best.sort_by(|a, b| b.0.total_cmp(&a.0));
        // What they said isn't kept.
        self.meanings.0.remove(text);
        best.into_iter().take(MOST).map(|(_, name)| name).collect()
    }

    /// Whether that setting may be what this is about at all. "Turn on the
    /// long-term updates" is nothing like "error reports", and to be asked
    /// about those is worse than to hear that it can't be done.
    pub(super) fn may_be_about(&mut self, text: &str, setting: &str) -> bool {
        const AT_ALL: f32 = 0.55;
        self.how_close_to(text, setting)
            .is_none_or(|near| near >= AT_ALL)
    }

    /// The closest of everything that is said about a setting.
    fn how_close_to(&mut self, text: &str, setting: &str) -> Option<f32> {
        preferences::tellings()
            .filter(|(name, _)| *name == setting)
            .filter_map(|(_, said)| self.how_close(text, said))
            .reduce(f32::max)
    }

    /// "Go to sleep after 20 minutes on battery" was taken for a timer, and
    /// one of the settings says it far better than that.
    pub(super) fn is_far_from(&mut self, text: &str, taken_for: &str, setting: &str) -> bool {
        const CLEARLY: f32 = 0.08;
        let of_setting = self.how_close_to(text, setting).unwrap_or_default();
        let of_taken = match taken_for.is_empty() {
            true => Some(0.0),
            false => self.how_close(text, taken_for),
        };
        of_setting >= 0.75 && of_taken.is_some_and(|taken| of_setting >= taken + CLEARLY)
    }

    fn read_meanings(&mut self, texts: &[String]) -> Option<()> {
        let embedder = self.parts.embedder.clone()?;
        if self.meanings.0.is_empty() && embedder.model().starts_with(READ_BY) {
            self.meanings.0.extend(read_before());
        }
        let new: Vec<String> = texts
            .iter()
            .filter(|t| !self.meanings.0.contains_key(*t))
            .cloned()
            .collect();
        for some in new.chunks(32) {
            let read = embedder.embed(some).ok()?;
            self.meanings.0.extend(some.iter().cloned().zip(read));
        }
        embedder.forget();
        Some(())
    }

    /// Do what lies closest, or ask whether that was meant.
    pub(super) fn as_the_nearest(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let asks = text.contains('?') || asks_how_it_is(text) || asks_how(text) || self.only_asks;
        let near = match self.nearest(text, progress)? {
            Near::Sure(request) | Near::Maybe(request)
                if self.learned.is_known_wrong(text, &request)
                    || super::fits::only_wonders(text, &request) && !only_looks(&request)
                    || self.only_asks && !only_looks(&request) =>
            {
                return None
            }
            // Read on a guess, and nothing of theirs is touched on one.
            Near::Sure(request) if sense::writes(&request) => Near::Maybe(request),
            Near::Maybe(request) if only_looks(&request) => Near::Sure(request),
            near => near,
        };
        // "When did they release Lantern Weather" has a word of it, and is
        // about something that happened somewhere else.
        if asks_what_was(text) && matches!(near, Near::Sure(_) | Near::Maybe(_) | Near::Look(_)) {
            return None;
        }
        // "The largest ocean" is no folder, however close the words are.
        if matches!(near, Near::Sure(_) | Near::Maybe(_) | Near::Look(_))
            && sure::wants_a_fact(text)
            && !is_about_the_computer(text)
            && self.brain.keeps_it_here()
        {
            progress(Progress::Doing(t!("cloud_voice.thinking").into()));
            if let Some(reply) = self.read_first(text, progress) {
                return Some(reply);
            }
            if let Some(reply) = self.known_of_the_world(text) {
                return Some(self.may_be_old(text, reply));
            }
            if matches!(near, Near::Look(_)) && self.is_about_the_world(text) {
                let reply = Reply::say(t!("sure.i_dont_know"));
                return Some(self.offer_to_look(text, reply, progress));
            }
        }
        if let Near::Sure(request) | Near::Maybe(request) = &near {
            if let Some(reply) = self.better_than(session, text, request, progress) {
                return Some(reply);
            }
        }
        match near {
            Near::Data(what, wants) => {
                self.data_subject = Some(what);
                Some(Reply::say(self.about_their_data((what, wants))).for_anyone())
            }
            Near::Canon => Some(self.chat_about(session, text, progress)),
            Near::Look(title) => {
                Some(self.work_on(session, Job::question(text).looking_at(title), progress))
            }
            // "Is the wifi on" is no wish to have it on.
            Near::Sure(request)
                if self.knows(&request) && (only_looks(&request) || !asks_how_it_is(text)) =>
            {
                let reply = self.as_mended(session, &request, progress);
                self.note_what_it_meant(text, &request, &reply);
                Some(reply)
            }
            Near::Sure(request) | Near::Maybe(request) => {
                self.hunch = Some(request);
                // A question may get a better answer than one of these.
                (!asks)
                    .then(|| self.go_by_the_hunch(session, text, Reply::sorry(""), progress))
                    // The guess left out what they named, so it is none.
                    .filter(|reply| !reply.text.is_empty())
            }
        }
    }
}

/// Looking something up changes nothing, so a likely guess will do.
pub(super) fn only_looks(request: &str) -> bool {
    let looks = ["what", "how ", "why ", "show my ", "show all ", "check "];
    looks.iter().any(|start| request.starts_with(start))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::assistant::engine::is_built_in;
    use crate::core::canon::character_canon_paco::initialize_paco_canon;
    use crate::core::canon::matcher::normalize;
    use crate::core::canon::resolver::CanonResolver;

    #[test]
    fn every_request_is_one_i_know() {
        let all = REQUESTS.iter().map(|request| without_braces(request));
        let unknown: Vec<String> = all.filter(|request| !is_built_in(request)).collect();
        assert!(unknown.is_empty(), "{unknown:?}");
    }

    /// All that can be asked for or about, for whoever adds a language.
    /// `UPDATE_THE_LIST=1` writes it.
    #[test]
    fn the_language_file_has_every_request() {
        let requests = REQUESTS.iter().map(|r| r.to_string());
        let looks = crate::core::assistant::machine::ways_to_ask().map(|(ask, _)| ask.to_string());
        let data = my_data::ways_to_ask().map(|(ask, _, _)| ask);
        let place = concat!(env!("CARGO_MANIFEST_DIR"), "/lang/en/hears.toml");
        let now = std::fs::read_to_string(place).unwrap();
        let mut file = String::from(HEARS);
        for (about, asks) in [
            (
                "What I can do. Keep what is in braces as an example.",
                requests.collect::<Vec<_>>(),
            ),
            ("What I can look up on this computer.", looks.collect()),
            ("What I keep.", data.collect()),
        ] {
            file += &format!("\n# {about}\n");
            let mut seen = Vec::new();
            for ask in asks {
                if !seen.contains(&ask) {
                    file += &format!("{ask:?} = []\n");
                    seen.push(ask);
                }
            }
        }
        if std::env::var_os("UPDATE_THE_LIST").is_some() {
            std::fs::write(place, file).unwrap();
        } else {
            assert_eq!(now, file, "run this with UPDATE_THE_LIST=1");
        }
    }

    const HEARS: &str = "\
# How people say what TalkOS can do. A test makes this file from the code.
#
# In English each line says it already. Another language gets a few of its own
# ways between the brackets, and any other way is found by its meaning:
#
#     \"make the volume quieter\" = [\"baja el volumen\", \"más bajito\"]
";

    fn every_text() -> Vec<String> {
        let requests = REQUESTS.iter().map(|r| without_braces(r));
        let ways = crate::core::assistant::machine::ways_to_ask();
        let canon = about::ways(&CanonResolver::new(), &initialize_paco_canon());
        let mut all: Vec<String> = requests
            .chain(ways.map(|(ask, _)| ask.to_string()))
            .chain(preferences::tellings().map(|(_, said)| said.to_string()))
            .chain(my_data::ways_to_ask().map(|(ask, _, _)| ask))
            .chain(canon.into_iter().map(|way| way.text))
            .collect();
        let mut there = std::collections::HashSet::new();
        all.retain(|text| there.insert(text.clone()));
        all
    }

    #[test]
    fn every_text_was_read_before() {
        let read: HashMap<String, Vec<f32>> = read_before().collect();
        for text in every_text() {
            let long = read.get(&text).map_or(0, Vec::len);
            assert_eq!(long, 768, "{text}: run write_what_was_read");
        }
    }

    /// `TALKOS_OLLAMA=http://127.0.0.1:11434 cargo test write_what_was_read -- --ignored`
    #[test]
    #[ignore = "makes a file, with a real Ollama"]
    fn write_what_was_read() {
        let place = std::env::var("TALKOS_OLLAMA").unwrap();
        // Only what is new, the rest was read already.
        let before: HashMap<&str, &str> = include_str!("near_meanings.txt")
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .collect();
        let every = every_text();
        let texts: Vec<&String> = every
            .iter()
            .filter(|t| !before.contains_key(t.as_str()))
            .collect();
        let ask = json!({ "model": READ_BY, "input": texts }).to_string();
        let answer = std::process::Command::new("curl")
            .args(["-s", "--noproxy", "*", "-d", &ask])
            .arg(format!("{place}/api/embed"))
            .output()
            .unwrap();
        let answer: serde_json::Value = serde_json::from_slice(&answer.stdout).unwrap();
        let mut lines: HashMap<&str, String> = before
            .iter()
            .map(|(text, numbers)| (*text, numbers.to_string()))
            .collect();
        for (text, numbers) in texts.iter().zip(answer["embeddings"].as_array().unwrap()) {
            let numbers: Vec<f64> = numbers
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_f64().unwrap())
                .collect();
            let most = numbers.iter().fold(0.0, |most: f64, n| most.max(n.abs()));
            let small: Vec<u8> = numbers
                .iter()
                .map(|n| (n / most * 127.0).round() as i8 as u8)
                .collect();
            lines.insert(text, BASE64.encode(small));
        }
        let file: String = every
            .iter()
            .map(|text| format!("{text}\t{}\n", lines[text.as_str()]))
            .collect();
        let to = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/core/assistant/near_meanings.txt"
        );
        std::fs::write(to, file).unwrap();
    }

    /// With a real Ollama, how many questions about TalkOS have the fact that
    /// answers them among those that a model gets to see.
    /// `TALKOS_OLLAMA=http://127.0.0.1:11434 cargo test the_facts_by_meaning -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a real Ollama"]
    fn the_facts_by_meaning() {
        let place = std::env::var("TALKOS_OLLAMA").unwrap();
        let read = read_before().collect();
        let ways = about::ways(&CanonResolver::new(), &initialize_paco_canon());
        for name in ["canon", "canon_unseen"] {
            let file = format!("{}/tests/people/{name}.tsv", env!("CARGO_MANIFEST_DIR"));
            let all = std::fs::read_to_string(file).unwrap();
            let rows: Vec<(String, &str)> = all
                .lines()
                .filter_map(|l| l.split_once('\t'))
                .map(|(fact, asked)| (normalize(&fact.replace('_', " ")), asked))
                .collect();
            let asked: Vec<&str> = rows.iter().map(|(_, asked)| *asked).collect();
            let ask = json!({ "model": READ_BY, "input": asked }).to_string();
            let answer = std::process::Command::new("curl")
                .args(["-s", "--noproxy", "*", "-d", &ask])
                .arg(format!("{place}/api/embed"))
                .output()
                .unwrap();
            let answer: serde_json::Value = serde_json::from_slice(&answer.stdout).unwrap();
            let mut there = 0;
            for ((fact, _), own) in rows.iter().zip(answer["embeddings"].as_array().unwrap()) {
                let own: Vec<f32> = serde_json::from_value(own.clone()).unwrap();
                there += usize::from(closest_facts(&own, &ways, &read).contains(fact));
            }
            println!("{name}: {there} of {} have their fact", rows.len());
            assert!(there * 10 >= rows.len() * 7);
        }
    }

    /// With a real Ollama, how many of the questions that nobody looks at
    /// end where they belong.
    /// `TALKOS_OLLAMA=http://127.0.0.1:11434 cargo test about_data_by_meaning -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a real Ollama"]
    fn about_data_by_meaning() {
        let place = std::env::var("TALKOS_OLLAMA").unwrap();
        let read: HashMap<String, Vec<f32>> = read_before().collect();
        for name in ["seen", "unseen"] {
            let file = format!(
                "{}/tests/people/about_talkos_{name}.tsv",
                env!("CARGO_MANIFEST_DIR")
            );
            let all = std::fs::read_to_string(file).unwrap();
            let asked: Vec<&str> = all.lines().filter_map(|l| l.split('\t').nth(2)).collect();
            let ask = json!({ "model": READ_BY, "input": asked }).to_string();
            let answer = std::process::Command::new("curl")
                .args(["-s", "--noproxy", "*", "-d", &ask])
                .arg(format!("{place}/api/embed"))
                .output()
                .unwrap();
            let answer: serde_json::Value = serde_json::from_slice(&answer.stdout).unwrap();
            let mut close = 0;
            for own in answer["embeddings"].as_array().unwrap() {
                let own: Vec<f32> = serde_json::from_value(own.clone()).unwrap();
                let near = my_data::ways_to_ask()
                    .filter_map(|(ask, _, _)| Some(likeness(&own, read.get(&ask)?)))
                    .fold(0.0, f32::max);
                close += usize::from(near >= ABOUT_DATA);
            }
            println!("{name}: {close} of {} are close enough", asked.len());
            assert!(close * 10 >= asked.len() * 7);
        }
    }

    #[test]
    fn what_a_thing_is_isnt_about_the_one_here() {
        for general in [
            "what is swap",
            "how does a firewall work",
            "what's a kernel",
            "why do computers crash",
        ] {
            assert!(asks_in_general(general), "{general}");
        }
        for here in [
            "is there any swap",
            "what is my ip",
            "what's the hostname",
            "which kernel is this",
            "how hot is it",
        ] {
            assert!(!asks_in_general(here), "{here}");
        }
    }

    #[test]
    fn only_their_own_words_go_in() {
        let timer = "set a timer for {20 minutes}";
        let tidy = "tidy up my [downloads]";
        for (word, request, said, there) in [
            (
                "45 minutes",
                timer,
                "ding me in 45 minutes",
                Some("45 minutes"),
            ),
            ("20 minutes", timer, "ding me later", None),
            ("tidy up my pics", tidy, "tidy up my pics", Some("pics")),
            ("", tidy, "tidy up", None),
        ] {
            assert_eq!(theirs(word, request, said).as_deref(), there, "{word}");
        }
    }
}
