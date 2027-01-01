// ============================================================================
// File: talkos-core/src/core/assistant/plans.rs
// Module: Plans (the folder for shutdown, reminders, alarms and timers)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Shut down my PC in 2 hours": the AI fills in do, what and when, and this
// file turns that into a plan or a timer, shows what is planned and cancels it.
//
//   - Only the time is read from words, and nothing else stands in that blank.
//     schedule.rs does it.
//   - Where it goes: plans, reminders and alarms are rows in todos.rs, and
//     timers are in timers.rs, the same as before. The background clock does
//     them when they are due.
//   - Looked at: after each change the row or the timer is read back. Only if
//     it is there, or gone, the AI gets "done" with its number and time.
//   - By number: plans and timers count by themselves, so the list says
//     "plan 3" and "timer 3".
//   - Without a number a cancel goes by what it is: "the shutdown", "the pasta
//     timer". Only when exactly one fits is it cancelled.
//   - Right now: shutting down without a time asks first, the way it always did.
// ============================================================================

use super::blanks::{self, one_of, text, Did, Stop, Takes, PLANS};
use super::engine::{Assistant, Session};
use super::intent::Intent;
use super::reply::{Choice, Reply};
use super::schedule::{self, content_words, same, Draft};
use super::timer;
use super::understand::{exactly, understand};
use super::with_tools::{Found, Ran};
use crate::core::desktop::PowerAction;
use crate::core::timers::{self, Timer};
use crate::core::todos::{Kind, Todo};
use crate::t;
use chrono::{Duration, Local};
use serde_json::Value;

// ============================================================================
// Constants
// ============================================================================

const DO: &[&str] = &["new", "show", "cancel"];
const WHAT: &[&str] = &[
    "shut down",
    "restart",
    "open",
    "remind",
    "alarm",
    "timer",
    "stopwatch",
];

/// The blanks of this folder, for the AI.
pub(super) fn inputs() -> Value {
    let words = Takes::Words;
    blanks::inputs(
        &[
            ("do", Takes::OneOf(DO)),
            ("what", Takes::OneOf(WHAT)),
            ("when", words(|| t!("folders.plans_when"))),
            ("about", words(|| t!("folders.plans_about"))),
            ("number", words(|| t!("folders.plans_number"))),
        ],
        // A list or a cancel works without "what". But asked for only "do", a
        // small model leaves it out of something new too.
        &["do", "what"],
    )
}

/// What can be planned, for a word that isn't on a list.
fn only_these() -> Stop {
    blanks::only_can(PLANS, WHAT)
}

// ============================================================================
// One thing that is planned
// ============================================================================

/// A plan or a timer. They are kept in two places and count by themselves.
enum One {
    Plan(Todo),
    Timer(Timer),
}

impl One {
    /// Returns its name in the list: "plan 7", "timer 3".
    fn number(&self) -> String {
        match self {
            One::Plan(todo) => t!("folders.plan_number", id = todo.id),
            One::Timer(timer) => t!("folders.timer_number", id = timer.id),
        }
    }

    /// Returns what it is and when, in words: "shut down the computer, today at
    /// 6:00 PM", "pasta, 4 minutes left".
    fn in_words(&self) -> String {
        match self {
            One::Plan(todo) => schedule::in_words(todo),
            One::Timer(timer) => timer::in_the_list(timer, Local::now()),
        }
    }

    /// Returns its line in the list that the AI gets.
    fn as_a_line(&self) -> String {
        [self.number(), self.in_words()].join(": ")
    }

    /// Returns what it is called in our line under the answer: "Shutdown",
    /// "Reminder", "Pasta timer".
    fn kind(&self) -> String {
        match self {
            One::Timer(timer) => timer::kind_in_words(timer),
            One::Plan(todo) if todo.kind == Kind::Remind => match schedule::rings(todo) {
                true => t!("folders.alarm").to_string(),
                false => t!("folders.reminder").to_string(),
            },
            One::Plan(todo) => match understand(&todo.text) {
                Some(Intent::Power(PowerAction::ShutDown)) => t!("folders.shutdown").to_string(),
                Some(Intent::Power(PowerAction::Restart)) => t!("folders.restart").to_string(),
                _ => schedule::with_capital(&todo.text),
            },
        }
    }

    /// Whether it is of the kind that stands in the blank "what".
    fn is_a(&self, what: &str) -> bool {
        match self {
            One::Timer(timer) => match what {
                "timer" => timer.kind == timers::Kind::Timer,
                "stopwatch" => timer.kind == timers::Kind::Stopwatch,
                "alarm" => timer.kind == timers::Kind::Alarm,
                _ => false,
            },
            One::Plan(todo) => match what {
                "alarm" => schedule::rings(todo),
                "remind" => todo.kind == Kind::Remind && !schedule::rings(todo),
                "shut down" => goes_off(&todo.text) == Some(PowerAction::ShutDown),
                "restart" => goes_off(&todo.text) == Some(PowerAction::Restart),
                "open" => todo.text.to_lowercase().starts_with("open "),
                _ => false,
            },
        }
    }

    /// Whether all of these words stand in what it is.
    fn is_called(&self, name: &[String]) -> bool {
        let own = content_words(&[self.kind(), self.in_words()].join(" "));
        name.iter()
            .all(|word| own.iter().any(|one| same(one, word)))
    }

    /// Returns when it is, for our line: "today at 6:00 PM", "10 minutes".
    fn when(&self) -> String {
        match self {
            One::Plan(todo) => schedule::when_in_words(todo),
            One::Timer(timer) => timer::length_in_words(timer),
        }
    }

    /// Returns our line under the answer: "Shutdown: today at 6:00 PM".
    fn our_line(&self) -> String {
        [self.kind(), self.when()].join(": ")
    }
}

/// Returns the list for the AI, one in each line.
fn in_lines(all: &[One]) -> String {
    let each = all.iter().take(blanks::AT_MOST).map(One::as_a_line);
    each.collect::<Vec<_>>().join("\n")
}

/// Returns whether these words, with nothing else in them, switch the computer
/// off or start it again.
pub(super) fn goes_off(words: &str) -> Option<PowerAction> {
    match exactly(words) {
        Some(Intent::Power(action @ (PowerAction::ShutDown | PowerAction::Restart))) => {
            Some(action)
        }
        _ => None,
    }
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Lets the computer go off one minute from now, for a word that they taught
    /// for it. The row says that they know already, so nothing warns them twice.
    pub(super) fn goes_off_in_a_minute(
        &mut self,
        session: &mut Session,
        action: PowerAction,
    ) -> Reply {
        let row = Todo {
            origin: schedule::TOLD_THEM.to_string(),
            due: Some(Local::now() + Duration::minutes(1)),
            ..Todo::new(Kind::Do, action.describe())
        };
        let row = match self.parts.todos.add(row) {
            Ok(row) => row,
            Err(e) => return Reply::sorry(t!("schedule.i_couldnt_write_that_down", e = e)),
        };
        session.just_planned = Some(row.id);
        let says = match action {
            PowerAction::Restart => t!("folders.restarts_soon"),
            _ => t!("folders.shuts_down_soon"),
        };
        let cancel = ["cancel plan ", &row.id.to_string()].concat();
        Reply::say(says).choice(t!("folders.cancel"), cancel)
    }

    /// The tool "plans".
    pub(super) fn in_plans(&mut self, session: &mut Session, input: &Value) -> Ran {
        blanks::as_ran(self.plans_by_blanks(session, input))
    }

    /// Whether an order in words is one of the seven things of this folder.
    /// Anything else at a time, like music every day at 8, has no blank here.
    pub(super) fn is_a_plan(&self, order: &str) -> bool {
        let goes_off = |request: &str| {
            matches!(
                understand(request),
                Some(Intent::Power(PowerAction::ShutDown | PowerAction::Restart))
            )
        };
        if let Some(draft) = schedule::understand(order) {
            let opens = draft.request.to_lowercase().starts_with("open ");
            return draft.remind || opens || goes_off(&draft.request);
        }
        let starts = |wish| matches!(wish, timer::Wish::Start { .. } | timer::Wish::Alarm(_));
        let now = exactly(order).is_some() && goes_off(order);
        now || timer::understand(order, &[], false).is_some_and(starts)
    }

    fn plans_by_blanks(&mut self, session: &mut Session, input: &Value) -> Did {
        let input = &blanks::sorted(input, DO, WHAT, "new");
        let to_do = one_of(PLANS, input, "do", DO).map_err(|_| only_these())?;
        match blanks::needed(to_do, "do")? {
            "show" => Ok(Found::facts(match self.all_planned().as_slice() {
                [] => t!("folders.nothing_planned").to_string(),
                all => t!(
                    "folders.planned_are",
                    all = in_lines(all),
                    ask = blanks::ask()
                ),
            })),
            "cancel" => self.cancels_one(input),
            _ => self.plans_something(session, input),
        }
    }

    /// Everything that is planned, and the timers that run.
    fn all_planned(&self) -> Vec<One> {
        let plans = self.plans().into_iter().map(One::Plan);
        let timers = self.parts.timers.all().into_iter().map(One::Timer);
        plans.chain(timers).collect()
    }

    // -- something new ----------------------------------------------------------

    fn plans_something(&mut self, session: &mut Session, input: &Value) -> Did {
        let what = blanks::needed(
            one_of(PLANS, input, "what", WHAT).map_err(|_| only_these())?,
            "what",
        )?;
        let (when, about) = (text(input, "when"), text(input, "about"));
        let now = |when: &str| ["now", "right now", "immediately"].contains(&when);
        let low = when.as_deref().map(str::to_lowercase);
        let is_now = low.as_deref().is_some_and(now);
        let action = match what {
            "shut down" => Some(PowerAction::ShutDown),
            "restart" => Some(PowerAction::Restart),
            _ => None,
        };
        match (what, action) {
            (_, Some(action)) if is_now => self.goes_off_now(session, action),
            ("open", _) if is_now => Err(blanks::use_the_tool("open")),
            ("stopwatch", _) => self.starts_a_timer(timers::Kind::Stopwatch, None, ""),
            _ => {
                let when = when.ok_or_else(no_time)?;
                match what {
                    "timer" => {
                        let length = timer::only_a_length(&when).ok_or_else(|| unclear(&when))?;
                        let name = about.unwrap_or_default();
                        self.starts_a_timer(timers::Kind::Timer, Some(length), &name)
                    }
                    _ => {
                        let time = schedule::only_a_time(&when, Local::now());
                        let time = time.ok_or_else(|| unclear(&when))?;
                        self.plans_it(session, what, action, about, time, &when)
                    }
                }
            }
        }
    }

    /// Going off right now asks first. What is open and not saved would be lost.
    fn goes_off_now(&mut self, session: &mut Session, action: PowerAction) -> Did {
        if let Some(waits) = self.waits_for_a_word(action.describe().to_string()) {
            return waits.map_err(Stop::Why);
        }
        let reply = self.act(session, Intent::Power(action), &mut |_| {});
        self.hands_on(session, reply)
    }

    /// Writes a plan, a reminder or an alarm down and reads it back.
    fn plans_it(
        &mut self,
        session: &mut Session,
        what: &str,
        action: Option<PowerAction>,
        about: Option<String>,
        time: Draft,
        when: &str,
    ) -> Did {
        // "remind me to call at 6" and "alarm at 7": the same in words, for a
        // button when they have to say so first.
        let (request, order) = match (what, action, about) {
            (_, Some(action), _) => (action.describe().to_string(), action.describe().to_string()),
            ("alarm", _, about) => {
                let name = about.unwrap_or_default();
                (name, "set an alarm".to_string())
            }
            (_, _, None) => {
                let says = t!("folders.about_missing", ask = blanks::ask());
                return Err(Stop::Exact(says));
            }
            ("open", _, Some(about)) => {
                let about = about.strip_prefix("open ").unwrap_or(&about).to_string();
                let request = ["open ", &about].concat();
                (request.clone(), request)
            }
            (_, _, Some(about)) => {
                let about = about.strip_prefix("to ").unwrap_or(&about).to_string();
                let order = ["remind me to ", &about].concat();
                (about, order)
            }
        };
        let order = [&order, " ", &schedule::in_an_order(when)].concat();
        // Somebody who gives that order means it, also with a page in the chat.
        let waits = match action.is_some() {
            true => self
                .waits_for_a_word(order)
                .map(|ran| ran.map_err(Stop::Why)),
            false => self.waits_for_them(&order),
        };
        if let Some(waits) = waits {
            return waits;
        }
        if what == "open" && !self.is_there_to_open(&request) {
            let what = request.trim_start_matches("open ");
            let says = t!("engine.i_cant_find_on_this_computer", missing = what);
            return Err(Stop::Why(says));
        }
        let signs_in = time.signed_in && what == "open";
        let draft = time.for_this(
            &request,
            what == "remind" || what == "alarm",
            what == "alarm",
        );
        session.just_planned = None;
        let reply = self.schedule(session, draft);
        if reply.asks {
            return Ok(Found::asks(reply));
        }
        let id = session.just_planned;
        let row = id.and_then(|id| self.parts.todos.get(id));
        match row.filter(|row| row.state.is_open()) {
            Some(row) => {
                let one = One::Plan(row);
                let cancel = ["cancel ", &one.number()].concat();
                let facts = t!("folders.planned", plan = one.as_a_line());
                let button = Choice::new(t!("folders.cancel"), cancel);
                Ok(blanks::done(facts, one.our_line(), vec![button]))
            }
            // The desktop starts that one itself, and has no row for it.
            None if signs_in && reply.ok => self.hands_on(session, reply),
            None => Err(Stop::Exact(t!("folders.didnt_save").to_string())),
        }
    }

    /// Whether there is something to open by that name, also a few programs that
    /// they put together themselves, like "my work apps".
    fn is_there_to_open(&self, request: &str) -> bool {
        let set = super::setups::understand(request);
        let is_set = set.is_some_and(|(name, _)| self.parts.setups.all().contains_key(&name));
        is_set
            || self
                .find_thing(request.trim_start_matches("open "))
                .is_some()
    }

    /// Starts a timer or a stopwatch, and looks whether it runs.
    fn starts_a_timer(&mut self, kind: timers::Kind, length: Option<i64>, name: &str) -> Did {
        let order = match (kind, length) {
            (timers::Kind::Timer, Some(length)) => {
                let length = timer::in_words(Duration::seconds(length));
                ["set a ", name, " timer for ", &length].concat()
            }
            _ => "start the stopwatch".to_string(),
        };
        let order = order.replace("  ", " ");
        if let Some(waits) = self.waits_for_them(&order) {
            return waits;
        }
        let reply = self.start_timer(kind, length, name);
        let all = self.parts.timers.all();
        let it = all
            .into_iter()
            .find(|one| reply.ok && Some(one.id) == self.last_timer);
        match it {
            Some(timer) => {
                let one = One::Timer(timer);
                let facts = t!("folders.runs", timer = timer_as_set(&one));
                Ok(blanks::done(facts, one.our_line(), reply.choices))
            }
            None => Err(Stop::Exact(t!("folders.didnt_save").to_string())),
        }
    }

    // -- cancel -----------------------------------------------------------------

    /// Finds the one that is meant by what it is: its kind, its name, or both.
    /// Returns what the AI hears when none fits or several do.
    fn the_plan_meant<'a>(&self, all: &'a [One], input: &Value) -> Result<&'a One, Stop> {
        // These say that something is planned, and not what.
        const NO_NAME: &[&str] = &[
            "plan",
            "planned",
            "scheduled",
            "timer",
            "alarm",
            "reminder",
            "remind",
            "one",
            "pc",
            "computer",
        ];
        let what = one_of(PLANS, input, "what", WHAT).ok().flatten();
        // A small model puts "shutdown" or "pasta" in any of these.
        let said: Vec<String> = ["about", "number"]
            .into_iter()
            .chain(what.is_none().then_some("what"))
            .filter_map(|blank| text(input, blank))
            .collect();
        let said = said.join(" ");
        let mut name = content_words(&said);
        name.retain(|word| !NO_NAME.iter().any(|no| same(no, word)));
        let (lines, ask) = (in_lines(all), blanks::ask());
        if what.is_none() && name.is_empty() {
            return Err(Stop::Exact(t!("folders.no_number", all = lines, ask = ask)));
        }
        let called = |one: &&One| one.is_called(&name);
        let of_kind = |one: &&One| what.is_none_or(|what| one.is_a(what));
        let mut fits: Vec<&One> = all.iter().filter(of_kind).filter(called).collect();
        // The name counts more than the kind, which is easy to get wrong.
        if fits.is_empty() && !name.is_empty() {
            fits = all.iter().filter(called).collect();
        }
        let as_lines = |some: &mut dyn Iterator<Item = &One>| some.map(One::as_a_line).collect();
        let lines: Vec<String> = match fits.as_slice() {
            [one] => return Ok(one),
            [] => as_lines(&mut all.iter()),
            several => as_lines(&mut several.iter().copied()),
        };
        Err(match fits.is_empty() {
            true => {
                let name = name.join(" ");
                let what = Some(name.as_str()).filter(|name| !name.is_empty());
                blanks::not_there(what.or(input["what"].as_str()).unwrap_or_default(), &lines)
            }
            false => blanks::several_fit(&lines),
        })
    }

    /// Takes one off, by its number or by what it is, and looks whether it's
    /// gone.
    fn cancels_one(&mut self, input: &Value) -> Did {
        let all = self.all_planned();
        if all.is_empty() {
            return Err(Stop::Exact(t!("folders.nothing_planned").to_string()));
        }
        let said = text(input, "number").unwrap_or_default();
        let digits: String = said.chars().filter(char::is_ascii_digit).collect();
        let (lines, ask) = (in_lines(&all), blanks::ask());
        let low = said.to_lowercase();
        let is_it = |one: &&One| match one {
            One::Plan(todo) => todo.id.to_string() == digits && !low.contains("timer"),
            One::Timer(timer) => timer.id.to_string() == digits && !low.contains("plan"),
        };
        let mut fits: Vec<&One> = all.iter().filter(is_it).collect();
        // "1" alone is a plan and a timer. The one that they named is meant.
        if fits.len() > 1 {
            let typed = content_words(self.was_read.as_deref().unwrap_or_default());
            let named = |one: &&&One| {
                let words = content_words(&one.in_words());
                words.iter().any(|w| typed.iter().any(|t| same(t, w)))
            };
            let one: Vec<&One> = fits.iter().filter(named).copied().collect();
            fits = if one.len() == 1 { one } else { fits };
        }
        let one = match fits.as_slice() {
            [one] => *one,
            [] if !digits.is_empty() => {
                let which = match low.contains("timer") {
                    true => t!("folders.timer_number", id = digits),
                    false => t!("folders.plan_number", id = digits),
                };
                let says = t!(
                    "folders.wrong_number",
                    which = which,
                    all = lines,
                    ask = ask
                );
                return Err(Stop::Exact(says));
            }
            // "3" alone with a plan 3 and a timer 3.
            [_, ..] => {
                let says = t!("folders.no_number", all = lines, ask = ask);
                return Err(Stop::Exact(says));
            }
            [] => self.the_plan_meant(&all, input)?,
        };
        let order = ["cancel ", &one.number()].concat();
        if let Some(waits) = self.waits_for_a_word(order) {
            return waits.map_err(Stop::Why);
        }
        let reply = self.takes_it_off(one);
        if !reply.ok || self.is_still_there(one) {
            return Err(blanks::because(reply));
        }
        let gone = [one.number(), one.in_words()].join(", ");
        let facts = t!("folders.cancelled", gone = gone);
        let what = one.kind().to_lowercase();
        let line = t!("folders.cancelled_line", what = what, when = one.when());
        Ok(blanks::done(facts, line, reply.choices))
    }

    fn takes_it_off(&mut self, one: &One) -> Reply {
        match one {
            One::Plan(todo) => self.cancel_plans(&schedule::Which::Number(todo.id)),
            One::Timer(timer) => self.stop_timer(&timer::Which::Number(timer.id), Local::now()),
        }
    }

    fn is_still_there(&self, one: &One) -> bool {
        match one {
            One::Plan(todo) => {
                let row = self.parts.todos.get(todo.id);
                row.is_some_and(|row| row.state.is_open())
            }
            One::Timer(timer) => self.parts.timers.all().iter().any(|t| t.id == timer.id),
        }
    }
}

/// A timer that was just started, with its whole length: "timer 3: pasta, 10
/// minutes".
fn timer_as_set(one: &One) -> String {
    let about = match one {
        One::Timer(timer) => timer::as_it_was_set(timer),
        One::Plan(_) => one.in_words(),
    };
    [one.number(), about].join(": ")
}

fn no_time() -> Stop {
    Stop::Exact(t!("folders.time_missing", ask = blanks::ask()))
}

fn unclear(when: &str) -> Stop {
    Stop::Exact(t!("folders.time_unclear", when = when, ask = blanks::ask()))
}

// END OF FILE
