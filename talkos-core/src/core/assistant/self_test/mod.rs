//! "Test yourself": Paco against the bare AI, on the computer where he runs.
//!
//! Is Paco as good as the model that he is made with? Only a run on the real
//! computer tells, with its own model and its own speed. So he can ask
//! himself some hundred everyday questions, each one twice: once to the model
//! alone and once through himself. It only collects. Which answer is better
//! is for somebody else to say.
//!
//! The Paco that is asked is another one, in a program and a folder of its
//! own, see [`room`]. This part here is the person's Paco: he starts it, says
//! how far it is and stops it. He doesn't bring it up himself, since it is
//! for whoever works on him.

mod kept;
mod models;
mod questions;
mod report;
mod room;
mod run;

pub use kept::Which;
pub use models::{Client, Models};
pub use run::{searches_at, Run};

use self::kept::{Begun, Kept, Place};
use super::engine::{Assistant, Pending, Session};
use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::core::paths;
use crate::t;
use chrono::Local;
use std::time::{Duration, Instant};

/// What the service is started with to do the work: this, and which model.
pub const FLAG: &str = "--self-test";
const UNIT: &str = "talkos-self-test";
/// What a yes to the question about the cost says for them.
const WITH_THE_COST: &str = "start self test with cloud model for up to 50 cents";
const WEB_WITH_THE_COST: &str = "start web test with cloud model for up to 50 cents";
const IN_THE_CLOUD: &str = "test yourself with the cloud model";
const WITH_THE_ONE_HERE: &str = "test yourself with the model here";
const WEB_IN_THE_CLOUD: &str = "test your web search with the cloud model";
const WEB_WITH_THE_ONE_HERE: &str = "test your web search with the model here";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// `None` is whoever thinks for them now.
    Start(Option<Which>),
    /// The same with questions about the world, which are looked up.
    StartWeb(Option<Which>),
    /// They have seen what it may cost.
    Paid(Which),
    GoOn,
    HowFar,
    Stop,
}

/// Only what names it, so that a test at school stays one.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text
        .trim()
        .to_lowercase()
        .replace(['-', '\u{2019}', '\''], " ");
    let words = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !SAYS_NOTHING.contains(w));
    let said = words
        .collect::<Vec<_>>()
        .join(" ")
        .replace("selftest", "self test");
    if said == WITH_THE_COST {
        return Some(Wish::Paid(Which::Cloud));
    }
    if said == WEB_WITH_THE_COST {
        return Some(Wish::Paid(Which::WebCloud));
    }
    let (said, which) = without_the_model(&said);
    let is = |all: &[&str]| all.contains(&said);
    if is(START) {
        return Some(Wish::Start(which));
    }
    if is(START_WEB) {
        let which = which.map(|which| match which.is_cloud() {
            true => Which::WebCloud,
            false => Which::WebHere,
        });
        return Some(Wish::StartWeb(which));
    }
    match which {
        Some(_) => None,
        None if is(HOW_FAR) => Some(Wish::HowFar),
        None if is(STOP) => Some(Wish::Stop),
        None if is(GO_ON) => Some(Wish::GoOn),
        None => None,
    }
}

const SAYS_NOTHING: &[&str] = &[
    "please", "paco", "hey", "ok", "okay", "now", "can", "could", "you", "your", "the", "a",
    "again", "then", "just", "thanks",
];
const START: &[&str] = &[
    "test yourself",
    "self test",
    "run self test",
    "start self test",
    "do self test",
    "begin self test",
    "run test of yourself",
    "start test of yourself",
    "test yourself against bare ai",
    "test yourself against bare model",
];
const START_WEB: &[&str] = &[
    "test web search",
    "test web searches",
    "test web look up",
    "test web look ups",
    "test web lookup",
    "test web lookups",
    "test yourself on web",
    "run web test",
    "start web test",
    "run self test on web",
];
const HOW_FAR: &[&str] = &[
    "how far is test",
    "how far is self test",
    "how far are with test",
    "how far are with self test",
    "how far along is test",
    "how far along is self test",
    "how is self test going",
    "how is test of yourself going",
    "is self test done",
    "is self test finished",
];
const STOP: &[&str] = &[
    "stop test",
    "stop self test",
    "stop testing yourself",
    "end self test",
    "cancel self test",
    "quit self test",
];
const GO_ON: &[&str] = &[
    "go on with test",
    "go on with self test",
    "continue self test",
    "continue test",
    "resume self test",
];

/// "... with the cloud model", taken off the end.
fn without_the_model(said: &str) -> (&str, Option<Which>) {
    const NAMED: &[(&str, Which)] = &[
        (" with cloud model", Which::Cloud),
        (" with cloud", Which::Cloud),
        (" in cloud", Which::Cloud),
        (" with local model", Which::Here),
        (" with model here", Which::Here),
    ];
    let named = NAMED
        .iter()
        .find_map(|(end, which)| Some((said.strip_suffix(end)?, Some(*which))));
    named.unwrap_or((said, None))
}

/// They are talking to him, so a test that works lets go of the model.
pub(super) fn someone_asks() {
    Place::usual().someone_asks();
}

/// One is running right now.
pub fn is_working() -> bool {
    Place::usual().is_working()
}

impl Assistant {
    /// `None` where "the test" can't be this one, because there never was one.
    pub(super) fn about_the_self_test(
        &mut self,
        session: &mut Session,
        text: &str,
    ) -> Option<Reply> {
        let wish = understand(text)?;
        let place = Place::usual();
        let last = place.last();
        let of_its_own = matches!(wish, Wish::Start(_) | Wish::StartWeb(_) | Wish::Paid(_));
        if !of_its_own && last.is_none() && !text.to_lowercase().contains("self") {
            return None;
        }
        session.pending = None;
        let there = self.brain.thinks_there() && self.brain.cloud.is_some();
        Some(match wish {
            Wish::StartWeb(_) if !self.searches_the_web() => {
                Reply::sorry(t!("self_test.no_search_key"))
                    .choice(t!("web_search.set_it_up"), "add a web search key")
            }
            Wish::Start(None) if there => self
                .ask_about_the_cost(session, Which::Cloud)
                .choice(t!("self_test.with_the_one_here"), WITH_THE_ONE_HERE),
            Wish::StartWeb(None) if there => self
                .ask_about_the_cost(session, Which::WebCloud)
                .choice(t!("self_test.with_the_one_here"), WEB_WITH_THE_ONE_HERE),
            Wish::Start(None) => self.test_with(Which::Here),
            Wish::StartWeb(None) => self.test_with(Which::WebHere),
            Wish::Start(Some(which)) | Wish::StartWeb(Some(which)) => match which.is_cloud() {
                true => self.ask_about_the_cost(session, which),
                false => self.test_with(which),
            },
            Wish::Paid(which) => self.test_with(which),
            Wish::GoOn => match last.filter(can_go_on).map(|kept| kept.begun.which) {
                Some(which) if which.is_cloud() => self.ask_about_the_cost(session, which),
                Some(which) => self.test_with(which),
                None => none_to_talk_about(),
            },
            Wish::HowFar => last.map_or_else(none_to_talk_about, |kept| how_far(&place, &kept)),
            Wish::Stop => self.stop_the_test(&place, last),
        })
    }

    /// The cloud costs something, so it has a yes of its own.
    fn ask_about_the_cost(&mut self, session: &mut Session, which: Which) -> Reply {
        if self.brain.cloud.is_none() {
            return Reply::sorry(t!("self_test.no_cloud"));
        }
        let order = questions::order(which);
        let items = order.iter().filter_map(|nth| questions::one(which, *nth));
        let items: Vec<_> = items.collect();
        let yes = match which.is_web() {
            true => WEB_WITH_THE_COST,
            false => WITH_THE_COST,
        };
        session.pending = Some(Pending::Offered(yes.into()));
        let mut text = t!(
            "self_test.may_it_cost",
            count = items.len(),
            about = models::in_dollars(models::roughly(&items)),
            most = models::in_dollars(models::MOST)
        );
        if which.is_web() {
            let searches = t!("self_test.takes_searches", count = items.len());
            text = [searches, text].join(" ");
        }
        Reply::ask(text, "yes")
    }

    /// Begin, or go on with the one that isn't finished.
    fn test_with(&mut self, which: Which) -> Reply {
        let place = Place::usual();
        if place.is_working() {
            return place.last().map_or_else(none_to_talk_about, |kept| {
                let how_far = how_far(&place, &kept);
                Reply::so_already(how_far.text)
            });
        }
        let model = match self.model_to_test(which) {
            Ok(model) => model,
            Err(why) => return *why,
        };
        let before = place.read(which).filter(|kept| {
            let same = kept.begun.model == model && kept.begun.questions == questions::mark(which);
            same && can_go_on(kept)
        });
        let done = before.as_ref().map(Kept::done);
        let kept = match before {
            Some(kept) => kept,
            None => match self.begin_a_test(&place, which, model) {
                Ok(kept) => kept,
                Err(why) => return Reply::sorry(t!("self_test.didnt_start", why = why)),
            },
        };
        if let Err(why) = self.let_it_work(which) {
            return Reply::sorry(t!("self_test.didnt_start", why = why));
        }
        let file = paths::friendly(&kept.begun.report);
        let items = kept.begun.items;
        Reply::say(match done {
            Some(done) if done > 0 => {
                t!("self_test.goes_on", done = done, all = items, file = file)
            }
            _ if which.is_web() => t!("self_test.web_started", all = items, file = file),
            _ => t!("self_test.started", all = items, file = file),
        })
    }

    fn begin_a_test(&self, place: &Place, which: Which, model: String) -> Result<Kept, String> {
        let at = Local::now();
        let desktop = self.known_folder("desktop");
        let desktop = desktop.unwrap_or_else(|| self.parts.home.clone());
        let kept = place.begin(Begun {
            which,
            model,
            questions: questions::mark(which),
            items: questions::order(which).len(),
            at,
            report: report::place_in(&desktop, which, at),
        })?;
        if let Some(cloud) = self.brain.cloud.as_ref().filter(|_| which.is_cloud()) {
            // The test has a list of its own, and theirs has to be complete.
            let went = t!("self_test.what_goes_out", count = kept.begun.items);
            let gate = &self.parts.gate;
            gate.note(cloud.host(), cloud.model(), &went)?;
        }
        Ok(kept)
    }

    fn model_to_test(&self, which: Which) -> Result<String, Box<Reply>> {
        if which.is_cloud() {
            let cloud = self.brain.cloud.as_ref();
            return cloud
                .map(|cloud| cloud.model().to_string())
                .ok_or_else(|| Box::new(Reply::sorry(t!("self_test.no_cloud"))));
        }
        let model = self.settings.local.model.clone();
        let (places, runner) = (&self.parts.models_from, &self.parts.runner);
        if super::get_model::has_the_model(places, runner, &model) {
            return Ok(model);
        }
        let sorry = Reply::sorry(t!("self_test.no_model_here"));
        let there = self.brain.cloud.is_some();
        let sorry = sorry.choice_if(
            there,
            t!("self_test.with_the_cloud"),
            match which.is_web() {
                true => WEB_IN_THE_CLOUD,
                false => IN_THE_CLOUD,
            },
        );
        Err(Box::new(sorry))
    }

    /// On its own, so that an update of TalkOS doesn't cut it off, and behind
    /// everything else that wants the computer.
    fn let_it_work(&self, which: Which) -> Result<(), String> {
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        // As the system calls it once an update has put another in its place.
        let me = me.to_string_lossy().replace(" (deleted)", "");
        let same_folders: String = ["TALKOS_DATA_DIR", "TALKOS_CONFIG_DIR"]
            .iter()
            .filter_map(|name| Some((name, std::env::var(name).ok()?)))
            .map(|(name, folder)| format!("--setenv={} ", quote(&[name, "=", &folder].concat())))
            .collect();
        let started = self.look_up(&format!(
            "systemd-run --user --collect --quiet --unit={UNIT} --nice=19 \
             -p IOSchedulingClass=idle -p StandardOutput=null {same_folders}{} {FLAG} {}",
            quote(&me),
            which.word()
        ));
        match started.success() {
            true => Ok(()),
            false => Err(started.stderr.trim().to_string()),
        }
    }

    fn stop_the_test(&mut self, place: &Place, last: Option<Kept>) -> Reply {
        let Some(kept) = last else {
            return none_to_talk_about();
        };
        if !place.is_working() {
            return how_far(place, &kept);
        }
        if let Err(e) = place.say_stop() {
            return Reply::sorry(e.to_string());
        }
        const PATIENCE: Duration = Duration::from_secs(5);
        let until = Instant::now() + PATIENCE;
        while place.is_working() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        if place.is_working() {
            self.look_up(&format!("systemctl --user stop {UNIT}"));
        }
        // It may have finished one more.
        let kept = place.read(kept.begun.which).unwrap_or(kept);
        let (done, all) = (kept.done(), kept.begun.items);
        if done == 0 {
            return Reply::say(t!("self_test.stopped_early"));
        }
        match report::write(&kept) {
            Err(why) => Reply::sorry(why),
            Ok(()) => {
                let file = paths::friendly(&kept.begun.report);
                Reply::say(t!("self_test.stopped", done = done, all = all, file = file))
            }
        }
        .choice(t!("self_test.go_on"), "go on with the self test")
    }
}

/// One that has used up what it may cost would end again at once.
fn can_go_on(kept: &Kept) -> bool {
    !kept.is_done() && kept.spent < models::MOST * 0.9
}

fn none_to_talk_about() -> Reply {
    Reply::say(t!("self_test.none")).choice(t!("self_test.start"), "test yourself")
}

fn how_far(place: &Place, kept: &Kept) -> Reply {
    let (done, all) = (kept.done(), kept.begun.items);
    let file = paths::friendly(&kept.begun.report);
    if kept.is_done() {
        return Reply::say(t!("self_test.is_done", all = all, file = file));
    }
    if place.is_working() {
        let mut text = t!("self_test.so_far", done = done, all = all);
        if let Some(left) = kept.left() {
            text.push(' ');
            text.push_str(&about_left(left));
        }
        return Reply::say(text).choice(t!("self_test.stop"), "stop the self test");
    }
    let text = match &kept.ended {
        Some(why) => {
            t!(
                "self_test.it_broke_off",
                done = done,
                all = all,
                why = why,
                file = file
            )
        }
        None => t!("self_test.is_paused", done = done, all = all),
    };
    let label = t!("self_test.go_on");
    Reply::say(text).choice_if(can_go_on(kept), label, "go on with the self test")
}

fn about_left(left: Duration) -> String {
    let minutes = left.as_secs().div_ceil(60);
    match minutes {
        0..=90 => t!("self_test.minutes_left", count = minutes),
        _ => t!("self_test.hours_left", count = (minutes + 30) / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_asked_for_by_name() {
        for (text, wish) in [
            ("test yourself", Wish::Start(None)),
            ("Paco, please test yourself.", Wish::Start(None)),
            ("run the self test", Wish::Start(None)),
            ("Run your self-test now", Wish::Start(None)),
            ("start the selftest", Wish::Start(None)),
            (
                "test yourself with the cloud model",
                Wish::Start(Some(Which::Cloud)),
            ),
            (
                "run the self test in the cloud",
                Wish::Start(Some(Which::Cloud)),
            ),
            (
                "test yourself with the local model",
                Wish::Start(Some(Which::Here)),
            ),
            ("how far is the test?", Wish::HowFar),
            ("how far are you with the test", Wish::HowFar),
            ("stop the test", Wish::Stop),
            ("stop the self test", Wish::Stop),
            ("go on with the self test", Wish::GoOn),
            (WITH_THE_COST, Wish::Paid(Which::Cloud)),
            (WEB_WITH_THE_COST, Wish::Paid(Which::WebCloud)),
            ("test your web search", Wish::StartWeb(None)),
            ("test yourself on the web", Wish::StartWeb(None)),
            (WEB_IN_THE_CLOUD, Wish::StartWeb(Some(Which::WebCloud))),
            (WEB_WITH_THE_ONE_HERE, Wish::StartWeb(Some(Which::WebHere))),
            (IN_THE_CLOUD, Wish::Start(Some(Which::Cloud))),
            (WITH_THE_ONE_HERE, Wish::Start(Some(Which::Here))),
        ] {
            assert_eq!(understand(text), Some(wish), "{text}");
        }
    }

    #[test]
    fn other_tests_are_left_alone() {
        for text in [
            "test",
            "test my microphone",
            "how do I test myself for anemia",
            "test my knowledge of france",
            "how far is the moon",
            "stop",
            "stop the timer",
            "I have a test tomorrow",
            "how is the test going to be graded",
            "run a speed test",
            "how far is the test with the cloud",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    #[test]
    fn nobody_is_told_that_it_exists() {
        for ability in super::super::abilities::requests() {
            assert_eq!(understand(ability), None, "{ability}");
        }
    }
}
