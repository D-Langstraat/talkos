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

use super::everyday::{self, Everyday};
use super::intent::Intent;
use super::understand::exactly;

use super::*;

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
        false reads_at_once::may_take_over(text);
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
        false tools_tab::understand(text);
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
        false self_test::understand(text);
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
        false super::players::on_the_line(bare);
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
            | Intent::WhatHeRead(_)
            | Intent::ShowStores
            | Intent::Boxes(_)
            | Intent::ShowWindows
            | Intent::SkillsIn(_)
            | Intent::Installed
    )
}

/// With one of these an order begins, and what it wants stands behind it.
const ONLY_LEADS_IN: &[&str] = &["set", "turn", "make", "put", "change", "switch", "take"];

/// "Night mode" is Night: these only say what kind of thing has that name.
const ONLY_SAYS_WHAT_IT_IS: &[&str] = &["mode", "look", "theme", "style"];

/// The same, with the talk around it: "because my sister is asleep". Where
/// nobody can read that, it might as well say "unless".
pub(super) fn left_anywhere(text: &str, reading: &Reading) -> Vec<String> {
    // Too long to try it word by word, so nothing says that it's all of it.
    if text.split_whitespace().count() > LONGEST {
        return vec![text.to_string()];
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let same = |words: &[&str]| of(&words.join(" ")).as_ref() == Some(reading);
    // Without it, and with a word that nobody knows in its place. A rule that
    // knows every word it lets through stumbles over that one.
    let unused = |at: usize| {
        let mut rest = words.clone();
        rest[at] = "qzxwv";
        let other = same(&rest);
        rest.remove(at);
        other && same(&rest)
    };
    let says_something = |at: &usize| {
        let word = words[*at].to_lowercase();
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        let leads = ONLY_LEADS_IN.contains(&word) || ONLY_SAYS_WHAT_IT_IS.contains(&word);
        !word.is_empty() && !super::front::is_small(word) && !leads
    };
    let lie = (0..words.len())
        .filter(says_something)
        .filter(|at| unused(*at));
    lie.map(|at| words[at].to_string()).collect()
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
}
