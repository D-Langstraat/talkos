//! Whether a quick rule understood the whole sentence, or only two words of it.
//!
//! A rule that sees "give me" and "list" in "give me a list of practical bash
//! commands" may think of a shopping list, and what the sentence was about is
//! what it left lying. So before a rule may do anything, each word that says
//! something is taken out once. When the rule reads the same without it, the
//! rule never used it. Words that carry nothing, or that say again what the
//! rule heard, may lie there. Any other word means that the rule didn't
//! understand, and then it doesn't act.
//!
//! No rule has to know about this, and nothing here knows any rule.

use super::brain::{json_in, Carries, Question, Task};
use super::engine::{
    might_be_an_order, only_tells, pick, talks_or_asks, Assistant, OnProgress, Session,
};
use super::everyday::{self, Everyday};
use super::intent::Intent;
use super::nearest::NEAR_ENOUGH;
use super::reply::{Progress, Reply};
use super::understand::exactly;
use super::work::Job;
use super::*;
use crate::core::ai_router::LlmChatMessage;
use crate::core::text::is_typo_of;
use crate::t;
use serde_json::json;

/// What a rule made of a text.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Reading {
    /// Which rule it was.
    pub(super) rule: String,
    /// Everything the rule took from the words.
    pub(super) took: String,
    /// It would show something, and change nothing.
    pub(super) looks: bool,
}

/// How many words are still looked at one by one.
const LONGEST: usize = 40;

/// The first quick rule that reads something in this, in the order in which
/// they are asked.
pub(super) fn of(text: &str) -> Option<Reading> {
    let bare = engine::unwrapped(text).map(|(bare, _)| bare);
    let bare = bare.as_deref().unwrap_or(text);
    macro_rules! rules {
        ($($looks:literal $read:expr;)*) => {
            $(if let Some(found) = $read {
                let rule = stringify!($read).to_string();
                let took = format!("{rule}{found:?}");
                return Some(Reading { rule, took, looks: $looks });
            })*
        };
    }
    rules! {
        false timer::understand(text, &[], false);
        false commands::understand(bare).filter(commands::Wish::changes);
        true commands::understand(bare);
        false meant::about_ways(text);
        false desktop_words::on_its_own(text);
        false reads_at_once::understand(text);
        false few_words::understand(text);
        false get_picture::open_or_only_show(text);
        false reads_at_once::may_offer_the_cloud(text);
        false goes_along::understand(text);
        false close_button::understand(text, false);
        false after_drop::understand(text);
        false save_it::understand(text);
        false own_desktop::understand(text);
        false mic_button::understand(text).map(|shown| (shown, mic_button::by_name(text)));
        false as_background::understand(text);
        false clock::understand(bare);
        false beside_time::understand(text);
        false going::understand(text);
        false asked_first::understand(text);
        false permissions::understand(text);
        false one_password::understand(text);
        false drawn_here::understand(text);
        true runs_on::understand(text);
        false players::understand(text);
        true suggest::understand(text);
        true suggest::any_of(text);
        false get_picture::understand(text);
        true read_page::understand(text);
        false dns::understand(text);
        true firewall::understand(text).filter(|w| *w == firewall::Wish::IsIt);
        false firewall::understand(text);
        true networks::understand(text).filter(|w| *w == networks::Wish::Kept);
        false networks::understand(text);
        true power_mode::understand(text).filter(|w| *w == power_mode::Wish::Which);
        false power_mode::understand(text);
        false app_notices::understand(text);
        false sound_devices::understand(text);
        false computer_name::understand(text);
        false time_zone::understand(text);
        false night_light::understand(text);
        false finish::understand(text);
        true news::understand(text).then_some(());
        true wifi_password::understand(text).then_some(());
        true said_before::understand(text);
        true help_menu::understand(text);
        false menu::understand(text);
        false setup_screen::understand(text).then_some(());
        true firmware::understand(text).then_some(());
        false folder_levels::understand(text);
        true read_in::understand(text);
        true in_use::understand(text);
        true sends::understand(text);
        true stays::understand(text);
        false resolution::understand(text);
        false installers::understand(text);
        false backup::understand(text);
        true snapshots::understand(text).filter(asks_first);
        false snapshots::understand(text);
        false housekeeping::understand(text);
        true was_busy::understand(text);
        false shape::understand(text);
        true back_then::understand(text).filter(|wish| !matches!(wish, back_then::Wish::Back(..)));
        false back_then::understand(text);
        true changed::understand(text);
        false workspaces::understand(text);
        false layouts::understand(text);
        false bookmarks::understand(text);
        false bookmarks::connects_the_share(text);
        false places::understand(text);
        false speaks::understand(text);
        false temper::understand(text);
        false private_chat::understand(bare);
        false setups::understand(text);
        true my_data::understand(text, None);
        false look::understand(text);
        false old_chats::understand(text);
        false chats::understand(bare);
        false copying::understand(bare);
        false speaking_up::how_much(text);
        true slow::understand(text);
        false one_color::understand(bare);
        false dress::understand(bare);
        false copying::newest_on_top(bare);
        false own_parts::put(bare);
        false pieces::understand(bare);
        false browser::understand(text);
        true hot_keys::understand(bare).filter(|w| matches!(w, hot_keys::Wish::List | hot_keys::Wish::WhatIs(_) | hot_keys::Wish::Mine(_)));
        false hot_keys::understand(bare);
        false typed_in::understand(text);
        false open_key::understand(bare);
        false place::understand(bare).map(|wish| (wish, place::only_goes_there(bare)));
        false icon_sizes::understand(text);
        false icons::understand(bare);
        true set_now::understand(bare);
    }
    let reworded = everyday::reword(text);
    let text = reworded.as_deref().unwrap_or(text);
    if let Some(found) = everyday::understand(text) {
        let looks = only_shows(&found);
        let took = format!("everyday {found:?}");
        let rule = up_to_what_it_took(&took);
        return Some(Reading { rule, took, looks });
    }
    let this_year = chrono::Datelike::year(&chrono::Local::now());
    rules! {
        false schedule::about_plans(text);
        true to_do::understand(text).filter(to_do::Ask::only_shows);
        false to_do::understand(text);
        false schedule::understand(text);
        false make::understand(text, this_year);
    }
    let found = exactly(text)?;
    let looks = only_answers(&found);
    let took = format!("{found:?}");
    let rule = up_to_what_it_took(&took);
    Some(Reading { rule, took, looks })
}

/// "Volume" of "Volume(40)".
fn up_to_what_it_took(took: &str) -> String {
    let name = took.split(['(', '{']).next().unwrap_or_default();
    name.trim().to_string()
}

/// Whether one of the rules above reads this, and not only the general ones
/// that open and move whatever is named.
pub(super) fn has_a_rule(text: &str) -> bool {
    let general = exactly(text).map(|found| format!("{found:?}"));
    of(text).is_some_and(|reading| {
        !reading.took.starts_with("everyday ") && Some(reading.took) != general
    })
}

/// Going back to a snapshot says what that means and waits for a clear yes, so
/// nothing happens on a guess.
fn asks_first(wish: &snapshots::Wish) -> bool {
    !matches!(
        wish,
        snapshots::Wish::Make | snapshots::Wish::BeforeUpdates(_)
    )
}

fn only_shows(ask: &Everyday) -> bool {
    use Everyday::*;
    !matches!(
        ask,
        FromTheTrash(_)
            | BackUp(_)
            | AddToList { .. }
            | OffTheList { .. }
            | Tidy(_)
            | Upkeep(
                upkeep::Upkeep::Update | upkeep::Upkeep::UpdateAndCleanUp | upkeep::Upkeep::CleanUp
            )
            | MakeRoom(_)
            | GetModel
            | RemoveModel
            | StopTheDownload
            | AskAgain
            | WebSearch { .. }
            | Wallpaper(_)
            | OneColor(_)
            | NewEnding { .. }
    )
}

fn only_answers(intent: &Intent) -> bool {
    matches!(
        intent,
        Intent::Fact(_)
            | Intent::Weather(_)
            | Intent::Calculate(_)
            | Intent::FindFiles(_)
            | Intent::SearchInFiles(_)
            | Intent::SearchChats(_)
            | Intent::Help
            | Intent::AllSkills
            | Intent::WhichSettings
            | Intent::ExplainFailure
            | Intent::Explain(_)
            | Intent::DescribeCommand(_)
            | Intent::WhatYouChanged
            | Intent::WhatYouRan
            | Intent::WhatYouKnow
            | Intent::WhatFrustratedThem
            | Intent::ShowStores
            | Intent::Boxes(_)
            | Intent::ShowWindows
            | Intent::SkillsIn(_)
            | Intent::Installed
    )
}

/// So close in meaning are a request and the words for it, while talk with the
/// same words in it hardly ever is. Tried with what made-up people say.
const SAYS_THE_SAME: f32 = 0.66;

/// Close enough to ask whether that was meant.
const WORTH_ASKING: f32 = 0.6;

/// What becomes of a guess that rests on some of the words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    /// The whole sentence says it too.
    Do,
    /// It may be that, so they are asked.
    Ask,
    /// They want something done, and not that.
    AnotherJob,
    /// They want an answer.
    Answer,
    /// They want nothing, and only tell something.
    Talk,
    /// Too much of the sentence is about something else.
    Drop,
}

impl Assistant {
    /// A quick rule has something to say about a few of these words, and left
    /// others lying. What it heard is done only when a look at the whole
    /// sentence says the same.
    pub(super) fn half_understood(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if self.sensing || self.by_menu || self.following || self.stood_for.is_some() {
            return None;
        }
        let taught = self.learned.wants(text).is_some() || self.corrects(text);
        let whole = open_parts::read(text, &(self.parts.apps)()).is_some();
        if taught || whole || pick(text, &session.choices).is_some() {
            return None;
        }
        let reading = of(text).filter(|reading| !reading.looks)?;
        let left = left_over(text, &reading);
        if left.is_empty() {
            return None;
        }
        let heard = heard(text, &reading);
        self.log("INFO", &format!("left over: {}", left.join(" ")));
        match self.weigh(text, &heard, left.len(), progress) {
            Verdict::Do => {
                let reply = self.on_a_guess(|me| me.as_mended(session, &heard, progress));
                self.note_what_it_meant(text, &heard, &reply);
                Some(reply)
            }
            // Said back in pieces, it would be no question that anyone can
            // answer.
            Verdict::Ask if !might_be_an_order(&heard) => {
                Some(self.no_known_request(session, text, progress))
            }
            Verdict::Ask => {
                self.hunch = Some(heard);
                let unsure = Reply::missed(t!("engine.im_not_sure_what_you_meant"));
                Some(self.offer_the_hunch(text, unsure))
            }
            Verdict::AnotherJob => {
                if let Some(reply) = self.as_understood_by_model(session, text, progress) {
                    return Some(reply);
                }
                Some(self.work_on(session, Job::new(text), progress))
            }
            Verdict::Answer | Verdict::Drop => {
                self.only_asks = true;
                Some(self.no_known_request(session, text, progress))
            }
            Verdict::Talk => Some(self.chat(session, text, progress)),
        }
    }

    /// Whether a guess that left words lying is what the sentence says. What
    /// touches something of theirs is never done on a guess, however good.
    pub(super) fn weigh(
        &mut self,
        text: &str,
        guess: &str,
        lying: usize,
        progress: OnProgress,
    ) -> Verdict {
        if self.learned.is_known_wrong(text, guess) || self.leaves_out_a_name(text, guess) {
            return Verdict::Drop;
        }
        let sure = match sense::writes(guess) || pieces::changes_it_all(guess) {
            true => Verdict::Ask,
            false => Verdict::Do,
        };
        let close = self.how_close(text, guess);
        if close.is_some_and(|close| close >= SAYS_THE_SAME) {
            return sure;
        }
        progress(Progress::Doing(
            t!("engine.working_out_what_you_mean").into(),
        ));
        let worth_asking = close.is_some_and(|close| close >= WORTH_ASKING);
        match self.what_they_want(text) {
            // "A loud noise might wake you" orders nothing by its form.
            Some('A') if close.is_none_or(|close| close >= NEAR_ENOUGH) => {
                match might_be_an_order(text) || !begins_with_a_thing(text) {
                    true => sure,
                    false => Verdict::Ask,
                }
            }
            Some('A') => Verdict::AnotherJob,
            Some(_) if worth_asking => Verdict::Ask,
            Some('B') => Verdict::Answer,
            Some(_) => Verdict::Talk,
            None if worth_asking => Verdict::Ask,
            // Nothing here can tell. Where more was said beside it than went
            // into it, it was about something else.
            None if close.is_none()
                && (lying <= 2 || !talks_or_asks(text) && !only_tells(text)) =>
            {
                Verdict::Ask
            }
            None => Verdict::Drop,
        }
    }

    /// One short look at the sentence by a model, with three answers to choose
    /// from, so that a small one can do it. It doesn't see the guess, because
    /// then it only looks for reasons against that.
    fn what_they_want(&mut self, text: &str) -> Option<char> {
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new("system", t!("sure.what_they_want")),
                LlmChatMessage::new("user", text),
            ],
            schema: Some(json!({
                "type": "object",
                "properties": { "is": { "type": "string", "enum": ["A", "B", "C"] } },
                "required": ["is"]
            })),
            max_tokens: Some(20),
            ..Question::with(Carries::OnlyTheirWords)
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
        json_in(&answer.text)["is"].as_str()?.chars().next()
    }
}

/// "The street", "a loud noise": a thing comes first, and no person who wants
/// something.
fn begins_with_a_thing(text: &str) -> bool {
    let first = text.split_whitespace().next().unwrap_or_default();
    ["the", "a", "an", "there", "this", "that", "these", "those"]
        .iter()
        .any(|word| first.eq_ignore_ascii_case(word))
}

/// What the rule heard, as a request that can be shown: the usual words for
/// it, or those of theirs that it needed.
pub(super) fn heard(text: &str, reading: &Reading) -> String {
    if let Some(usual) = exactly(text).and_then(|intent| intent.in_words()) {
        return usual;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let words = needed(&words, &|said| {
        of(&said.join(" ")).as_ref() == Some(reading)
    });
    let heard = words.join(" ");
    let heard = heard.trim_matches([',', '.', '!', '?', ' ']);
    heard.to_string()
}

/// The words that say something and that a quick rule has no use for.
pub(super) fn left_over(text: &str, reading: &Reading) -> Vec<String> {
    let usual = exactly(text).and_then(|intent| intent.in_words());
    let about = usual.unwrap_or_else(|| text.to_string());
    unused(text, &about, &|said| of(said).as_ref() == Some(reading))
}

/// The same, with the talk around it: "because my sister is asleep". Where
/// nobody can read that, it might as well say "unless".
pub(super) fn left_anywhere(text: &str, reading: &Reading) -> Vec<String> {
    // Too long to try it word by word, so nothing says that it's all of it.
    if text.split_whitespace().count() > LONGEST {
        return vec![text.to_string()];
    }
    let usual = exactly(text).and_then(|intent| intent.in_words());
    let about = usual.unwrap_or_else(|| text.to_string());
    let same = |said: &str| of(said).as_ref() == Some(reading);
    unused_words(text, &about, &says_anything, &same).0
}

/// The same for what no rule read whole: every word that it was taken for
/// this without.
pub(super) fn over(text: &str, taken_for: &str, same: &dyn Fn(&str) -> bool) -> Vec<String> {
    match text.split_whitespace().count() > LONGEST {
        true => vec![text.to_string()],
        false => unused_words(text, taken_for, &says_anything, same).0,
    }
}

/// Words that nobody here knows too: they are what can't be read.
fn says_anything(word: &str) -> bool {
    sense::says_something_else(word)
        || !sense::is_known(word) && !super::front::is_small(&word.to_lowercase())
}

/// The words that say something, and without which it still `reads_the_same`.
/// Those that belong to what it is `about` don't count.
/// Where one part of the sentence is understood whole and says all of it, the
/// others are the talk around it: "turn it down, my sister is asleep".
pub(super) fn unused(
    text: &str,
    about: &str,
    reads_the_same: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    match unused_words(text, about, &sense::says_something_else, reads_the_same) {
        (_, true) => Vec::new(),
        (lie, false) => lie,
    }
}

/// All of them, and whether they are only the talk around it.
fn unused_words(
    text: &str,
    about: &str,
    counts: &dyn Fn(&str) -> bool,
    reads_the_same: &dyn Fn(&str) -> bool,
) -> (Vec<String>, bool) {
    let all: Vec<&str> = text.split_whitespace().collect();
    if all.len() > LONGEST {
        return (Vec::new(), false);
    }
    let same = |words: &[&str]| reads_the_same(&words.join(" "));
    let lying = |words: &[&str]| -> Vec<String> {
        // Without it, and with a word that nobody knows in its place. A rule
        // that knows every word it lets through stumbles over that one.
        let unused = |i: usize| {
            let mut rest = words.to_vec();
            rest[i] = "qzxwv";
            let other = same(&rest);
            rest.remove(i);
            other && same(&rest)
        };
        let lie: Vec<usize> = (0..words.len())
            .filter(|i| {
                let word = words[*i];
                counts(word)
                    && !sense::belongs(word, about)
                    && !is_a_slip(word, about)
                    && unused(*i)
            })
            .collect();
        if lie.is_empty() {
            return Vec::new();
        }
        // "Folders with subfolders" says one thing twice: either is enough,
        // and each can stand in for the other.
        let core = needed(words, &same);
        let lie: Vec<String> = lie
            .into_iter()
            .map(|i| words[i])
            .filter(|word| {
                let stands_in = |at: usize| {
                    let mut other = core.clone();
                    other[at] = *word;
                    let known = same(&other);
                    other[at] = "qzxwv";
                    known && !same(&other)
                };
                !(0..core.len()).any(stands_in)
            })
            .map(str::to_string)
            .collect();
        // One word beside many that all fit is no other meaning.
        let telling = core.iter().filter(|w| !sense::is_filler(w)).count();
        match lie.len() == 1 && telling >= PLENTY {
            true => Vec::new(),
            false => lie,
        }
    };
    let lie = lying(&all);
    let whole = !lie.is_empty()
        && parts(&all)
            .iter()
            .any(|part| reads_the_same(&part.join(" ")) && lying(part).is_empty());
    (lie, whole)
}

/// So many words that all lead to one thing leave little doubt.
const PLENTY: usize = 4;

/// The words without which it reads as something else.
fn needed<'a>(words: &[&'a str], same: &dyn Fn(&[&str]) -> bool) -> Vec<&'a str> {
    let mut words = words.to_vec();
    let mut at = 0;
    while at < words.len() {
        let word = words.remove(at);
        if !same(&words) {
            words.insert(at, word);
            at += 1;
        }
    }
    words
}

/// "Trun" beside "turn" is the same word.
fn is_a_slip(word: &str, about: &str) -> bool {
    let word = word.to_lowercase();
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    word.len() > 2
        && about
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .any(|other| other != word && is_typo_of(word, other) || is_swapped(word, other))
}

fn is_swapped(word: &str, other: &str) -> bool {
    let sorted = |w: &str| {
        let mut all: Vec<char> = w.chars().collect();
        all.sort_unstable();
        all
    };
    word != other && other.len() > 3 && sorted(word) == sorted(other)
}

/// The parts of a sentence, where a comma or a "because" sets them apart.
fn parts<'a>(words: &[&'a str]) -> Vec<Vec<&'a str>> {
    let mut parts = vec![Vec::new()];
    for word in words {
        let low = word.to_lowercase();
        if [
            "because", "since", "so", "but", "and", "cause", "cos", "as", "for",
        ]
        .contains(&low.as_str())
        {
            parts.push(Vec::new());
        }
        if let Some(part) = parts.last_mut() {
            part.push(*word);
        }
        if word.ends_with([',', '.', ';', ':', '!', '?']) {
            parts.push(Vec::new());
        }
    }
    // "If the computer could delete all the noise" is no wish to have it so.
    let supposes = |part: &Vec<&str>| {
        let first = part.first().map(|w| w.to_lowercase()).unwrap_or_default();
        [
            "if", "as", "when", "whenever", "while", "though", "although", "unless", "since",
            "because",
        ]
        .contains(&first.as_str())
    };
    parts.retain(|part| part.len() > 1 && part.len() < words.len() && !supposes(part));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// There are two lists of rules: this one, and the one that says whether an
    /// order is known at all. What stood only in one of them was read right by
    /// the model and then turned down.
    /// One of his looks is read by its name, with every word of it used.
    #[test]
    fn a_look_by_its_name() {
        for (text, look) in [
            ("change talkos to night mode", "Night"),
            ("put paco in pine mode", "Pine"),
            ("switch talkos to the cake look", "Cake"),
            ("i want your day look", "Day"),
            ("give yourself a christmas look", "Pine"),
        ] {
            let reading = of(text).expect(text);
            assert!(
                reading.took.ends_with(&format!("Ready({look:?})")),
                "{reading:?}"
            );
            assert!(left_anywhere(text, &reading).is_empty(), "{text}");
        }
    }

    #[test]
    fn what_is_read_here_is_known_as_an_order() {
        let here = include_str!("reading.rs");
        let from = here.find("    rules! {").expect("the rules");
        let here = &here[from..here.find("let found = exactly(text)?").expect("their end")];
        let known = include_str!("engine.rs");
        let known = &known[known.find("fn is_known_exactly").expect("the other list")..];
        let known = &known[..known.find("\n}\n").expect("its end")];
        // What is kept about somebody is asked for beside the list.
        const ALREADY: &[&str] = &["my_data::understand"];
        let missing: Vec<&str> = here
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                let rest = line.strip_prefix("true ");
                let rest = rest.or_else(|| line.strip_prefix("false "))?;
                rest.split('(').next()
            })
            .filter(|rule| !known.contains(rule) && !ALREADY.contains(rule))
            .collect();
        assert!(missing.is_empty(), "read, and not known: {missing:?}");
    }

    /// What made-up people call a setting, against the plain words for the
    /// same. Written before anything read it. Says how many are right.
    #[test]
    fn names_that_nobody_looked_at() {
        let (mut all, mut right, mut other) = (0, 0, 0);
        for line in include_str!("../../../tests/names_unseen.tsv").lines() {
            let Some((said, plain)) = line.split_once('\t') else {
                continue;
            };
            all += 1;
            let same = |text: &str| {
                let own = |_: &str| Vec::new();
                let sense = sense::of(text, &own, &everyday::is_a_place).filter(|s| s.sure);
                let text = sense.map_or(text.to_string(), |s| s.request);
                exactly(&text).or_else(|| exactly(&text.replace('-', " ")))
            };
            let (a, b) = (same(said), same(plain));
            right +=
                i32::from(a.is_some() && a == b || of(said).is_some() && of(said) == of(plain));
            other += i32::from(a.is_some() && b.is_some() && a != b);
        }
        println!("names: {right} of {all}, {other} taken for another");
        for said in include_str!("../../../tests/names_talk.tsv").lines() {
            let acts = exactly(said).filter(|i| matches!(i, Intent::Change(_) | Intent::System(_)));
            assert_eq!(acts, None, "{said}");
        }
        assert!(right >= 20 && other <= 2, "{right} of {all}, {other}");
    }

    /// A rule about one narrow thing takes nothing that people say about
    /// others. None of the files looked at is about what these read.
    #[test]
    fn narrow_rules_leave_the_rest_alone() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/people");
        // One that nobody has is left to the other rules.
        let there = |wish: &save_it::Wish| match wish {
            save_it::Wish::Perhaps(place) => {
                let place = place.to_lowercase();
                ["desktop", "documents", "downloads", "pictures", "music"].contains(&&*place)
            }
            _ => true,
        };
        let mut wrong = Vec::new();
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            // Some of it is about the x.
            if name.starts_with("menu") {
                continue;
            }
            // Those that nobody may look at show only which file it is.
            let secret = ["unseen", "rosa", "tomasz", "priya", "walt"]
                .iter()
                .any(|part| name.contains(part));
            let text = std::fs::read_to_string(&path).unwrap();
            for said in text.lines().flat_map(|line| line.split('\t')) {
                let taken = format!(
                    "{:?} {:?} {:?} {:?}",
                    save_it::understand(said).filter(there),
                    after_drop::understand(said),
                    close_button::understand(said, false),
                    own_desktop::understand(said),
                );
                if taken != "None None None None" {
                    let shown = if secret { "" } else { said };
                    wrong.push(format!("{name}: {shown}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// What each line in a file leaves lying: SEE=file cargo test
    /// what_is_left_lying -- --nocapture
    #[test]
    fn what_is_left_lying() {
        let Ok(files) = std::env::var("SEE") else {
            return;
        };
        for file in files.split(',') {
            let lines = std::fs::read_to_string(file).unwrap();
            for line in lines.lines().filter(|l| !l.starts_with('#')) {
                for said in line.split('\t') {
                    let own = |_: &str| Vec::new();
                    let sense = |text: &str| {
                        sense::of(text, &own, &everyday::is_a_place).map(|s| (s.request, s.sure))
                    };
                    if let (None, Some((request, true))) = (of(said), sense(said)) {
                        let left = unused(said, &request, &|t| {
                            sense(t).is_some_and(|(r, _)| r == request)
                        });
                        println!("SENSE {left:?} [{said}] {request}");
                    }
                    if let Some(reading) = of(said) {
                        let left = left_over(said, &reading);
                        let looks = if reading.looks { "looks" } else { "ACTS" };
                        println!(
                            "{looks} {left:?} [{said}] {}",
                            reading.took.chars().take(110).collect::<String>()
                        );
                    }
                }
            }
        }
    }
}
