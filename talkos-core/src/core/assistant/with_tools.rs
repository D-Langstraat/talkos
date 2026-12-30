//! The AI thinks, and the skills work out.
//!
//! Whoever answers a question gets the whole chat and a few skills to call,
//! each with a name, a line on what it is for, and typed inputs. It answers,
//! or it calls one. Our code checks what goes in, runs it and puts the result
//! back into the chat, and then it goes on, until it writes the answer. Every
//! call stays in the chat with what came out, so "how did you do that" has
//! something to go by.
//!
//! The rule for every skill in here, and for each one that is still to come:
//! a skill hands back figures, steps and facts, or says plainly what is
//! missing. It never writes the answer and never ends the turn. What was
//! asked, how many decimals they want and which letter is right is for whoever
//! has read the question.
//!
//! One of them can change something, and only right after they said to do it.
//! Anything else that would is offered on a button. Both go through the same
//! checks as if somebody had said it.

use super::abilities;
use super::brain::{Carries, NoAnswer, Question};
use super::brought::AT_MOST;
use super::chats::ChatLine;
use super::engine::{looks_secret, tokens, Assistant, OnProgress, Pending, Session, Turn};
use super::from_pages;
use super::gate::Personal;
use super::goes_along;
use super::intent::{Fact, Intent};
use super::make::{self, NewPaper, Paper};
use super::old_talk;
use super::pictures::{self, WIDE_HERE, WIDE_THERE};
use super::read_here;
use super::reply::{Choice, FromWhere, InSight, Progress, Reply};
use super::said_at::by_the_clock;
use super::save_it;
use super::shortcuts::Wish;
use super::thinking;
use super::{shape, temper, work};
use crate::core::ai_router::{LlmChatMessage, Tool, ToolCall};
use crate::core::calc::stats::{Cant, Like};
use crate::core::calc::steps;
use crate::core::calc::typed::{self, Wanted};
use crate::core::desktop::preferences;
use crate::core::exec::consent::Asking;
use crate::core::exec::journal::redact;
use crate::core::exec::lock;
use crate::core::exec::runner::stopping;
use crate::core::paths;
use crate::core::settings::{LookUp, Thinking};
use crate::core::text::shorten;
use crate::core::undo::Place;
use crate::t;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const THIS_COMPUTER: &str = "this_computer";
pub(super) const DO_IT: &str = "do_it";
pub(super) const TERMINAL: &str = "terminal";
const OPEN: &str = "open";
const CHANGE_SETTING: &str = "change_setting";
const MAKE_FILE: &str = "make_file";
const CHANGE_FILE: &str = "change_file";
pub(super) const READ_FILE: &str = "read_file";
/// What these hand back is nothing of this computer, or has a word of its own
/// on what goes along. Everything else is, also what is added later.
const NOT_FROM_HERE: &[&str] = &[
    "calculate",
    "statistics",
    "offer_a_button",
    "ubuntu_help",
    "what_paco_can_do",
    "look_at_picture",
    MAKE_FILE,
    from_pages::LOOK,
    old_talk::SEARCH,
    old_talk::REMEMBER,
];

fn looks_here(name: &str) -> bool {
    !NOT_FROM_HERE.contains(&name)
}

/// In letters.
const MOST_ON_A_BUTTON: usize = 48;
/// Whoever calls these learns nothing about this computer, only whether it
/// went well. So nobody is asked before them.
const TELLS_NOTHING: &[&str] = &[
    "calculate",
    "statistics",
    "offer_a_button",
    from_pages::LOOK,
    OPEN,
    CHANGE_SETTING,
];
/// Where their name belongs in something he writes for them. The name itself
/// stays on this computer.
const THEIR_NAME: &str = "[their name]";

/// What to tell whoever answers about a file that may not be read: where it
/// is, and that it opens for them alone.
pub(super) fn stays_with_them(file: &Path) -> String {
    let folder = file.parent().map_or(String::new(), paths::friendly);
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let order = ["open ", &paths::friendly(file)].concat();
    t!(
        "tools.holds_a_secret",
        name = name,
        folder = folder,
        order = order
    )
}

pub(super) fn does_something(skill: &str) -> bool {
    [
        DO_IT,
        OPEN,
        CHANGE_SETTING,
        TERMINAL,
        MAKE_FILE,
        CHANGE_FILE,
        old_talk::REMEMBER,
    ]
    .contains(&skill)
}

/// So often it may call something before it has to answer.
const MOST_CALLS: usize = 40;
/// Letters of a result that stay in the chat for the next questions.
const KEPT_OF_A_RESULT: usize = 4_000;
/// Letters of what a command printed that go along with the chat.
const OF_AN_OUTPUT: usize = 6_000;
/// So many of the newest pictures are seen again with each question.
const PICTURES_AGAIN: usize = 4;
/// So many may be looked at on the way to one answer.
const MOST_PICTURES: usize = 20;
/// What a picture weighs, about.
const TOKENS_OF_A_PICTURE: usize = 1_000;
/// The newest turns stay in, whatever they weigh.
const ALWAYS_IN: usize = 2;

/// A skill that was used for an answer, and what came out. It stays with the
/// answer for as long as the chat does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    pub name: String,
    pub input: Value,
    pub result: String,
    #[serde(default)]
    pub went_well: bool,
    /// The pages that it read, in the order of their numbers in the result.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<FromWhere>,
}

/// What a skill hands back.
#[derive(Default)]
pub(super) struct Found {
    /// Figures, steps and facts, for whoever answers.
    pub(super) facts: String,
    /// What is done now, in the words that they would read, for when nobody
    /// is left who could answer.
    pub(super) told: String,
    /// What they can look at under the answer: the steps, or the commands that
    /// ran with what they printed. Only what the answer rests on.
    pub(super) shown: Option<Shown>,
    /// Buttons that it asked for.
    pub(super) offers: Vec<Choice>,
    /// Pages on the web that it read.
    pub(super) read: Vec<FromWhere>,
    /// It needs their word first, and that question is the answer.
    pub(super) asks: Option<Box<Reply>>,
    /// Pictures to look at, with the words that go in front of them.
    pub(super) pictures: Option<(String, Vec<String>)>,
    /// What the window does or shows with it.
    pub(super) for_the_window: ForTheWindow,
}

/// What an answer has besides its words. Whoever answers can't say it again, so
/// it goes from the skill to the answer.
#[derive(Default)]
pub(super) struct ForTheWindow {
    chats: Vec<ChatLine>,
    pictures: Vec<InSight>,
    credit: Option<String>,
    copy: Option<String>,
    menu: Option<String>,
    step_aside: bool,
}

impl ForTheWindow {
    pub(super) fn of(reply: &mut Reply) -> Self {
        Self {
            chats: std::mem::take(&mut reply.chats),
            pictures: std::mem::take(&mut reply.pictures),
            credit: reply.credit.take(),
            copy: reply.copy.take(),
            menu: reply.menu.take(),
            step_aside: reply.step_aside,
        }
    }

    /// The newest one counts where there can only be one.
    fn and_then(&mut self, next: Self) {
        self.chats.extend(next.chats);
        self.pictures.extend(next.pictures);
        self.credit = next.credit.or(self.credit.take());
        self.copy = next.copy.or(self.copy.take());
        self.menu = next.menu.or(self.menu.take());
        self.step_aside |= next.step_aside;
    }

    fn goes_with(self, reply: Reply) -> Reply {
        Reply {
            chats: self.chats,
            pictures: self.pictures,
            credit: self.credit,
            copy: self.copy,
            menu: self.menu,
            step_aside: self.step_aside,
            ..reply
        }
    }
}

/// Letters of what stands behind a button that the AI gets to read as well.
const MOST_BEHIND: usize = 6_000;

pub(super) struct Shown {
    text: String,
    /// It is only shown when the answer takes something from it.
    when_used: bool,
}

impl Found {
    pub(super) fn facts(facts: impl Into<String>) -> Self {
        Self {
            facts: facts.into(),
            ..Self::default()
        }
    }

    /// Something that is so now, in the words that they would read.
    pub(super) fn done(said: String) -> Self {
        Self {
            facts: t!("tools.done", said = said),
            told: said,
            ..Self::default()
        }
    }
}

/// `Err` says what is missing or why it can't, and the turn goes on with that.
pub(super) type Ran = Result<Found, String>;

/// What a skill is for and what it takes, in fewer words.
type InFewerWords = (fn() -> &'static str, fn() -> Value);

struct Skill {
    name: &'static str,
    purpose: fn() -> &'static str,
    /// What stands in the window while it runs.
    doing: fn() -> &'static str,
    inputs: fn() -> Value,
    /// The same in fewer words, for the model on this computer. One without
    /// this is left out there: a long list is what makes a small one miss.
    here: Option<InFewerWords>,
    /// Whether there is any use for it now.
    is_there: fn(&Assistant) -> bool,
    run: fn(&mut Assistant, &mut Session, &Value) -> Ran,
}

fn one_text(name: &str, about: &str) -> Value {
    json!({
        "type": "object",
        "properties": { name: { "type": "string", "description": about } },
        "required": [name],
    })
}

/// Whether it is about the computer as a whole is said, and not read out of the
/// words.
fn question_about_here() -> Value {
    let mut inputs = one_text("question", t!("tools.about_this_computer"));
    let whole = json!({ "type": "boolean", "description": t!("tools.how_it_is_doing") });
    inputs["properties"]["how_it_is_doing"] = whole;
    inputs
}

pub(super) fn text_in(input: &Value, name: &str) -> Result<String, String> {
    let text = input[name].as_str().map(str::trim).unwrap_or_default();
    match text.is_empty() {
        true => Err(["\"", name, "\" is missing"].concat()),
        false => Ok(text.to_string()),
    }
}

fn inputs_of_a_new_file() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": t!("tools.file_name") },
            "folder": { "type": "string", "description": t!("tools.file_folder") },
            "kind": {
                "type": "string",
                "enum": ["text", "markdown", "document", "spreadsheet", "other"],
                "description": t!("tools.file_kind"),
            },
            "content": { "type": "string", "description": t!("tools.file_content") },
        },
        "required": ["name", "folder", "kind", "content"],
    })
}

fn inputs_of_a_search() -> Value {
    json!({
        "type": "object",
        "properties": {
            "words": {
                "type": "array", "items": { "type": "string" },
                "description": t!("tools.words_to_find"),
            },
            "folder": { "type": "string", "description": t!("tools.where_to_look") },
        },
        "required": ["words"],
    })
}

fn inputs_of_a_change() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": t!("tools.which_file") },
            "find": { "type": "string", "description": t!("tools.what_goes") },
            "put": { "type": "string", "description": t!("tools.what_comes") },
            "everywhere": { "type": "boolean", "description": t!("tools.each_time") },
        },
        "required": ["path", "find", "put"],
    })
}

fn inputs_of_a_command() -> Value {
    json!({
        "type": "object",
        "properties": {
            "command": { "type": "string", "description": t!("tools.the_command") },
            "says": { "type": "string", "description": t!("tools.what_it_does") },
        },
        "required": ["command", "says"],
    })
}

fn inputs_of_a_look() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": t!("tools.which_file") },
            "from_line": { "type": "integer", "description": t!("tools.from_line") },
        },
        "required": ["path"],
    })
}

fn inputs_of_a_button() -> Value {
    json!({
        "type": "object",
        "properties": {
            "order": { "type": "string", "description": t!("tools.the_order") },
            "label": { "type": "string", "description": t!("tools.the_label") },
        },
        "required": ["order", "label"],
    })
}

/// A path the way a file has it. In Bash it stands in quotes, and a model
/// writes it like that everywhere.
fn path_in(input: &Value, name: &str) -> Result<String, String> {
    text_in(input, name).map(|path| path.replace('"', ""))
}

const SKILLS: &[Skill] = &[
    Skill {
        name: "calculate",
        purpose: || t!("tools.calculate"),
        doing: || t!("tools.working_it_out"),
        inputs: || {
            json!({
                "type": "object",
                "properties": { "expressions": {
                    "type": "array", "items": { "type": "string" },
                    "description": t!("tools.expressions"),
                }},
                "required": ["expressions"],
            })
        },
        here: Some((
            || t!("tools.calculate_here"),
            || {
                let each = json!({ "type": "string" });
                json!({
                    "type": "object",
                    "properties": { "expressions": {
                        "type": "array", "items": each, "description": t!("tools.expressions_here"),
                    }},
                    "required": ["expressions"],
                })
            },
        )),
        is_there: |_| true,
        run: |_, _, input| calculate(input),
    },
    Skill {
        name: "statistics",
        purpose: || t!("tools.statistics"),
        doing: || t!("tools.working_it_out"),
        inputs: typed::inputs,
        here: Some((
            || t!("tools.statistics_here"),
            read_here::inputs_of_statistics,
        )),
        is_there: |_| true,
        run: Assistant::statistics,
    },
    Skill {
        name: THIS_COMPUTER,
        purpose: || t!("tools.this_computer"),
        doing: || t!("lookups.looking"),
        inputs: question_about_here,
        here: Some((|| t!("tools.this_computer_here"), question_about_here)),
        is_there: |_| true,
        run: Assistant::facts_about_here,
    },
    Skill {
        name: "programs_for",
        purpose: || t!("tools.programs_for"),
        doing: || t!("lookups.looking"),
        inputs: || one_text("job", t!("tools.the_job")),
        here: None,
        is_there: |_| true,
        run: |paco, _, input| {
            let job = text_in(input, "job")?;
            Ok(Found::facts(paco.programs_in_words(&job)))
        },
    },
    Skill {
        name: "ubuntu_help",
        purpose: || t!("tools.ubuntu_help"),
        doing: || t!("tools.reading_the_help"),
        inputs: || one_text("question", t!("tools.a_question")),
        here: None,
        is_there: |_| true,
        run: |paco, _, input| {
            let question = text_in(input, "question")?;
            let pages = paco.pages_about(&question);
            pages
                .map(Found::facts)
                .ok_or_else(|| t!("tools.no_page").to_string())
        },
    },
    Skill {
        name: "what_paco_can_do",
        purpose: || t!("tools.what_paco_can_do"),
        doing: || t!("lookups.looking"),
        inputs: || one_text("about", t!("tools.about_what")),
        here: None,
        is_there: |_| true,
        run: |paco, _, input| {
            let about = text_in(input, "about")?;
            let can = paco.orders_near(&about);
            Ok(Found::facts(match can.is_empty() {
                true => abilities::all_for_prompt(),
                false => can,
            }))
        },
    },
    Skill {
        name: DO_IT,
        purpose: || t!("tools.do_it"),
        doing: || t!("tools.doing_it"),
        inputs: || one_text("order", t!("tools.the_order")),
        here: Some((
            || t!("tools.do_it_here"),
            || one_text("order", t!("tools.the_order_here")),
        )),
        // It stays in the list, which the service keeps for the next question.
        is_there: |_| true,
        run: Assistant::do_it,
    },
    Skill {
        name: OPEN,
        purpose: || t!("tools.open"),
        doing: || t!("tools.opening"),
        inputs: || one_text("what", t!("tools.what_to_open")),
        here: Some((
            || t!("tools.open"),
            || one_text("what", t!("tools.what_to_open")),
        )),
        is_there: |_| true,
        run: Assistant::open_by_name,
    },
    Skill {
        name: CHANGE_SETTING,
        purpose: || t!("tools.change_setting"),
        doing: || t!("tools.setting_it"),
        inputs: super::by_name::inputs_of_a_setting,
        here: Some((
            || t!("tools.change_setting_here"),
            super::by_name::inputs_in_short,
        )),
        is_there: |_| true,
        run: Assistant::change_by_name,
    },
    Skill {
        name: MAKE_FILE,
        purpose: || t!("tools.make_file"),
        doing: || t!("tools.writing_it"),
        inputs: inputs_of_a_new_file,
        here: Some((|| t!("tools.make_file_here"), inputs_of_a_new_file)),
        is_there: |_| true,
        run: Assistant::make_a_file,
    },
    Skill {
        name: "search_files",
        purpose: || t!("tools.search_files"),
        doing: || t!("tools.looking_through"),
        inputs: inputs_of_a_search,
        here: Some((|| t!("tools.search_files_here"), inputs_of_a_search)),
        is_there: |_| true,
        run: |paco, session, input| {
            let words = &input["words"];
            let words: Vec<String> = match words.as_array() {
                Some(all) => all
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
                None => words.as_str().map(str::to_string).into_iter().collect(),
            };
            // "boiler notes" stands together in no file, and both words do.
            let words: Vec<String> = match paco.has_tools_here() {
                true => words
                    .iter()
                    .flat_map(|one| one.split_whitespace().map(str::to_string))
                    .collect(),
                false => words,
            };
            let folder = input["folder"]
                .as_str()
                .filter(|folder| !folder.trim().is_empty());
            let told = paco.looks_through_files(session, &words, folder)?;
            Ok(Found::facts(told))
        },
    },
    Skill {
        name: old_talk::SEARCH,
        purpose: || t!("old_talk.search"),
        doing: || t!("old_talk.looking"),
        inputs: old_talk::inputs_of_a_search,
        here: Some((
            || t!("old_talk.search_here"),
            old_talk::inputs_of_a_search_here,
        )),
        is_there: |_| true,
        run: Assistant::search_old_talk,
    },
    Skill {
        name: old_talk::REMEMBER,
        purpose: || t!("old_talk.remember"),
        doing: || t!("tools.doing_it"),
        inputs: old_talk::inputs_of_a_fact,
        here: Some((
            || t!("old_talk.remember_here"),
            old_talk::inputs_of_a_fact_here,
        )),
        is_there: |_| true,
        run: Assistant::remember_a_fact,
    },
    Skill {
        name: CHANGE_FILE,
        purpose: || t!("tools.change_file"),
        doing: || t!("tools.writing_it"),
        inputs: inputs_of_a_change,
        here: Some((|| t!("tools.change_file_here"), inputs_of_a_change)),
        is_there: |_| true,
        run: Assistant::change_a_file,
    },
    Skill {
        name: TERMINAL,
        purpose: || t!("tools.terminal"),
        doing: || t!("tools.doing_it"),
        inputs: inputs_of_a_command,
        here: Some((|| t!("tools.terminal_here"), inputs_of_a_command)),
        is_there: |_| true,
        run: Assistant::in_the_terminal,
    },
    Skill {
        name: READ_FILE,
        purpose: || t!("tools.read_file"),
        doing: || t!("documents.reading"),
        inputs: inputs_of_a_look,
        here: Some((|| t!("tools.read_file_here"), inputs_of_a_look)),
        is_there: |_| true,
        run: Assistant::read_a_file,
    },
    Skill {
        name: "look_at_picture",
        purpose: || t!("tools.look_at_picture"),
        doing: || t!("pictures.looking"),
        inputs: || one_text("path", t!("tools.which_picture")),
        here: Some((
            || t!("tools.look_at_picture_here"),
            || one_text("path", t!("tools.which_picture")),
        )),
        is_there: |paco| paco.brain.can_see(),
        run: Assistant::look_at_a_picture,
    },
    Skill {
        name: "offer_a_button",
        purpose: || t!("tools.offer_a_button"),
        doing: || t!("lookups.looking"),
        inputs: inputs_of_a_button,
        here: Some((|| t!("tools.offer_a_button_here"), inputs_of_a_button)),
        is_there: |_| true,
        run: Assistant::offer_a_button,
    },
    Skill {
        name: thinking::LONGER,
        purpose: || t!("thinking.longer"),
        doing: || t!("tools.thinking"),
        inputs: || json!({ "type": "object", "properties": {}, "required": [] }),
        here: Some((
            || t!("thinking.longer"),
            || json!({ "type": "object", "properties": {}, "required": [] }),
        )),
        is_there: |paco| paco.has_tools_here() && paco.brain.thinking == Thinking::Low,
        run: Assistant::think_longer,
    },
    Skill {
        name: from_pages::LOOK,
        purpose: || t!("from_pages.look_it_up"),
        doing: || t!("tools.looking_it_up"),
        inputs: from_pages::inputs,
        here: Some((|| t!("from_pages.look_it_up_here"), from_pages::inputs)),
        is_there: |paco| paco.settings.web.look_up != LookUp::Never,
        run: Assistant::look_on_the_web,
    },
];

/// What an answer says that nothing in this turn bears out, for the one who
/// wrote it.
pub(super) fn doubts(answer: &str, used: &[Used]) -> Option<&'static str> {
    if !super::engine::has_something_to_see(answer) {
        return Some(t!("tools.nothing_said"));
    }
    claims_too_much(answer, used).then(|| t!("tools.nothing_did_that"))
}

fn did_something(used: &[Used]) -> bool {
    used.iter()
        .any(|one| one.went_well && does_something(&one.name))
}

/// It says that something was done, and nothing was.
fn claims_too_much(answer: &str, used: &[Used]) -> bool {
    if did_something(used) || super::claims::is_a_whole_answer(answer) {
        return false;
    }
    let looked = used.iter().any(|one| one.went_well);
    let all = super::claims::says_what_he_did(answer);
    all.iter()
        .filter(|one| !(looked && super::claims::only_looked(one)))
        .any(|one| super::claims::reports_an_act(one))
}

/// What an answer goes back for.
struct Doubt {
    note: String,
    /// It said so twice, or the disk says otherwise. Now it has to look or do
    /// it.
    must_call: bool,
}

/// So often an answer goes back.
const TOLD_AT_MOST: usize = 2;

/// Each sum by itself, with ten digits, so one that can't be read doesn't take
/// the others along.
fn calculate(input: &Value) -> Ran {
    let all = &input["expressions"];
    let one = all.as_str().or(input["expression"].as_str());
    let all: Vec<&str> = match all.as_array() {
        Some(all) => all.iter().filter_map(Value::as_str).collect(),
        None => one.into_iter().collect(),
    };
    if all.is_empty() {
        return Err("\"expressions\" is missing".into());
    }
    let line = |sum: &str, is: &str| [sum, " = ", is].concat();
    let mut facts = Vec::new();
    // One that can't be read is no step of the way.
    let mut steps = Vec::new();
    for sum in all {
        match super::lookups::comes_to(sum) {
            Some(is) => {
                facts.push(line(sum, &is));
                steps.push(line(sum, &is));
            }
            None => facts.push(line(sum, t!("tools.not_a_sum"))),
        }
    }
    Ok(Found {
        shown: (!steps.is_empty()).then(|| Shown {
            text: steps.join("\n"),
            when_used: false,
        }),
        ..Found::facts(facts.join("\n"))
    })
}

fn why_not(cant: Cant) -> String {
    match cant {
        Cant::TooFew(needed) => t!("tools.too_few", count = needed),
        Cant::NoSpread => t!("tools.no_spread").to_string(),
        Cant::NotPaired => t!("tools.not_paired").to_string(),
        Cant::OutOfRange => t!("tools.out_of_range").to_string(),
    }
}

impl Assistant {
    /// Whether whoever answers can call skills: the one in the cloud, once
    /// somebody chose it and lets this chat go along, or the one here, where
    /// nothing goes anywhere.
    pub(super) fn has_tools(&self) -> bool {
        match self.brain.asks_the_cloud() {
            true => self.brain.thinks_there() && !self.is_private(),
            false => self.has_tools_here(),
        }
    }

    pub(super) fn has_tools_here(&self) -> bool {
        const FOR_A_WHILE: Duration = Duration::from_secs(60);
        let failed = self
            .failed_here
            .is_some_and(|at| at.elapsed() < FOR_A_WHILE);
        !failed && self.brain.has_tools_here()
    }

    pub(super) fn tools(&self) -> Vec<Tool> {
        let here = self.has_tools_here();
        let there = SKILLS.iter().filter(|skill| (skill.is_there)(self));
        let as_tool = |skill: &Skill| {
            let (purpose, inputs) = match here {
                true => skill.here?,
                false => (skill.purpose, skill.inputs),
            };
            Some(Tool {
                name: skill.name.to_string(),
                purpose: purpose().to_string(),
                inputs: inputs(),
            })
        };
        there.filter_map(as_tool).collect()
    }

    fn statistics(&mut self, _: &mut Session, input: &Value) -> Ran {
        let like = match self.settings.paco.counts_like_excel {
            true => Like::Excel,
            false => Like::Book,
        };
        let here = self.has_tools_here();
        let input = &match here {
            true => read_here::figures_side_by_side(input),
            false => input.clone(),
        };
        let wanted = typed::read(input).map_err(|why| {
            let kind = input["kind"].as_str().unwrap_or_default();
            match typed::needs(kind).filter(|_| here) {
                Some(needs) => t!("tools.it_needs", why = why, kind = kind, needs = needs),
                None => why,
            }
        })?;
        let figures = typed::figures(&wanted, like).map_err(why_not)?;
        let Wanted::Ask(ask) = &wanted else {
            return Ok(Found::facts(figures));
        };
        let steps = steps::work(ask, like).map_or(Vec::new(), |worked| worked.steps);
        let steps = steps.join("\n\n");
        Ok(Found {
            // The steps stand under the answer, and weigh the most of it.
            facts: match here {
                true => figures,
                false => t!("tools.figures_and_steps", figures = figures, steps = steps),
            },
            shown: (!steps.is_empty()).then_some(Shown {
                text: steps,
                when_used: false,
            }),
            ..Found::default()
        })
    }

    /// What the usual places say, or what a look with commands comes to.
    fn facts_about_here(&mut self, session: &mut Session, input: &Value) -> Ran {
        let question = text_in(input, "question")?;
        // His own timers and lists are none of the computer's, and a small
        // model doesn't tell the two apart. And what has an answer here in one
        // line leaves it nothing to make up.
        let has_an_answer = super::understand::exactly(&question).is_some()
            || super::timer::understand(&question, &[], false).is_some()
            || super::to_do::understand(&question).is_some();
        let has_an_answer =
            has_an_answer && super::nearest::only_looks(&question) && self.knows(&question);
        if has_an_answer && self.has_tools_here() {
            if let Ok(found) = self.do_it(session, &json!({ "order": question })) {
                return Ok(found);
            }
        }
        let as_a_whole = super::understand::exactly(&question) == Some(Intent::Fact(Fact::Health));
        if as_a_whole || input["how_it_is_doing"].as_bool() == Some(true) {
            return Ok(Found::facts(self.health_facts()));
        }
        let mut facts = Vec::new();
        let mut shown = Vec::new();
        for (command, says) in self.known_here(&question, None) {
            let (_, printed) = says.split_once('\n').unwrap_or(("", &says));
            shown.push(["$ ", &command, "\n", printed].concat());
            facts.push(says);
        }
        if facts.is_empty() {
            return Err(t!("tools.look_yourself").to_string());
        }
        Ok(Found {
            shown: (!shown.is_empty()).then(|| Shown {
                text: shown.join("\n\n"),
                when_used: true,
            }),
            ..Found::facts(facts.join("\n\n"))
        })
    }

    /// What he can do about this, and the settings that come near, with how
    /// they are now and what to say for each.
    pub(super) fn orders_near(&mut self, about: &str) -> String {
        const SETTINGS: usize = 6;
        let read = |place: &Place| self.hand().read(place).flatten();
        let settings = preferences::near_in_words(about, SETTINGS, read);
        [abilities::for_prompt(about), settings].concat()
    }

    /// A new file with something in it. Name, place and kind come one by one, so
    /// nothing has to be read out of a sentence.
    fn make_a_file(&mut self, session: &mut Session, input: &Value) -> Ran {
        self.they_only_asked()?;
        let (name, folder) = (text_in(input, "name")?, path_in(input, "folder")?);
        if make::is_no_name(&name) || name.contains('/') {
            return Err(t!("tools.no_file_name").to_string());
        }
        // Programs read their settings there, and start what stands there. In
        // the terminal it is seen what that would do.
        if super::hidden_places::reaches_hidden(&[&folder, "/", &name].concat()) {
            return Err(t!("tools.a_hidden_place").to_string());
        }
        // The terminal shows what it is about to do, and waits.
        if self.settings.commands.ask == Asking::More {
            return Err(t!("tools.they_see_it_first").to_string());
        }
        let mut content = input["content"].as_str().unwrap_or_default().to_string();
        if content.contains(THEIR_NAME) {
            let Some(theirs) = self.learned.name() else {
                return Err(t!("tools.name_not_known").to_string());
            };
            content = content.replace(THEIR_NAME, theirs);
        }
        let paper = match input["kind"].as_str().unwrap_or_default() {
            "text" => Paper::Text,
            "markdown" => Paper::Markdown,
            "document" => Paper::Document,
            "spreadsheet" => Paper::Spreadsheet,
            _ => Paper::Named,
        };
        let wanted = NewPaper {
            paper,
            name: Some(name),
            place: Some(folder),
        };
        self.to_write_in = Some(content);
        let reply = self.make_paper(session, wanted);
        self.to_write_in = None;
        if reply.asks {
            return Ok(Found {
                asks: Some(Box::new(reply)),
                ..Found::default()
            });
        }
        if !reply.ok {
            return Err(reply.text);
        }
        Ok(Found {
            offers: reply.choices,
            ..Found::done(reply.text)
        })
    }

    /// A question is no order. When the one who answers still sees one in it,
    /// it is put to them, and nothing happens before their yes.
    pub(super) fn they_only_asked(&self) -> Result<(), String> {
        match self.may_do {
            true => Ok(()),
            false => Err(t!("tools.nobody_said_so").to_string()),
        }
    }

    /// A part of a file for another, or all of it. The new one is written
    /// beside it first, so the step is a copy like any other: with the same
    /// checks, a copy of the old one, and a way back.
    fn change_a_file(&mut self, session: &mut Session, input: &Value) -> Ran {
        self.they_only_asked()?;
        let path = paths::expand_home(&path_in(input, "path")?);
        let path = match path.is_absolute() {
            true => path,
            false => self.parts.home.join(path),
        };
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        if let Some(closed) = self.shut_out(&path, false) {
            return Err(closed.text);
        }
        if looks_secret(&path) {
            return Err(stays_with_them(&path));
        }
        let was = std::fs::read_to_string(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::InvalidData => t!("tools.not_plain_text", name = name),
            _ => e.to_string(),
        })?;
        let (find, put) = (
            input["find"].as_str().unwrap_or_default(),
            input["put"].as_str().unwrap_or_default(),
        );
        let is = match (find.is_empty(), was.matches(find).count()) {
            (true, _) if put.is_empty() => return Err("\"put\" is missing".into()),
            (true, _) => put.to_string(),
            (false, 0) => return Err(t!("tools.not_in_the_file").to_string()),
            (false, 1) => was.replacen(find, put, 1),
            (false, _) if input["everywhere"] == json!(true) => was.replace(find, put),
            (false, count) => return Err(t!("tools.more_than_once", count = count)),
        };
        if is == was {
            return Err(t!("tools.same_as_before").to_string());
        }
        let folder = tempfile::Builder::new().prefix("talkos-").tempdir();
        let folder = folder.map_err(|e| e.to_string())?;
        let new = folder.path().join(&name);
        // It may wait there for a yes.
        self.drafts.push(folder);
        std::fs::write(&new, is).map_err(|e| e.to_string())?;
        let quoted = |path: &Path| crate::core::exec::plan::quote(&path.to_string_lossy());
        let command = ["cp ", &quoted(&new), " ", &quoted(&path)].concat();
        let says = t!("tools.changing", name = name);
        let ran = self.one_step(session, &command, &says)?;
        Ok(match ran.asks.is_some() {
            true => ran,
            false => Found::facts(t!("tools.changed", name = name)),
        })
    }

    /// What stands in a file, whatever program wrote it.
    fn read_a_file(&mut self, session: &mut Session, input: &Value) -> Ran {
        let path = self.may_look_into(session, &path_in(input, "path")?)?;
        let from = &input["from_line"];
        let from = from.as_u64().or_else(|| from.as_str()?.trim().parse().ok());
        let says = self.what_stands_in(&path, from.unwrap_or(1) as usize)?;
        Ok(Found::facts(says))
    }

    /// The picture itself goes along with the next question.
    fn look_at_a_picture(&mut self, session: &mut Session, input: &Value) -> Ran {
        let path = self.may_look_into(session, &path_in(input, "path")?)?;
        let pictures = self.to_be_seen(&path)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Ok(Found {
            pictures: Some((t!("tools.this_picture", name = name), pictures)),
            ..Found::facts(t!("tools.picture_comes", name = name))
        })
    }

    /// One command, held against the same rules as any other.
    fn in_the_terminal(&mut self, session: &mut Session, input: &Value) -> Ran {
        let command = text_in(input, "command")?;
        let says = text_in(input, "says").unwrap_or_default();
        if let Some(off) = self.without_bash() {
            return Err(off.text);
        }
        self.one_step(session, &command, &says)
    }

    fn one_step(&mut self, session: &mut Session, command: &str, says: &str) -> Ran {
        let Some(mut job) = self.open_job.take() else {
            return Err(t!("tools.nobody_said_so").to_string());
        };
        let went = self.step_of_a_tool(session, &mut job, says, command, &mut |_| {});
        match went {
            Err(asks) => Ok(Found {
                asks: Some(asks),
                ..Found::default()
            }),
            Ok(came) => {
                self.open_job = Some(job);
                came.map(Found::facts)
            }
        }
    }

    /// One order, the way they could have said it, and what came of it.
    fn do_it(&mut self, session: &mut Session, input: &Value) -> Ran {
        let order = self.or_their_own_words(text_in(input, "order")?);
        // Whoever would get to see it doesn't open that door.
        if goes_along::only_they_can(&order) {
            return Err(t!("old_talk.only_they_can").to_string());
        }
        // Bash has a way of its own, with a look at what it does. Here it would
        // pass for something that they typed.
        if matches!(
            super::understand::understand(&order),
            Some(Intent::Command(_))
        ) {
            return Err(t!("tools.that_is_bash").to_string());
        }
        if self.is_for_them_to_say(&order) {
            return Ok(Found {
                asks: Some(Box::new(self.ask_whether(&order, order.clone()))),
                ..Found::default()
            });
        }
        // What their words mean is theirs to say. A page or a file may ask for
        // it as well, so somebody else's phrase is put to them.
        if let Some(Wish::Make(words, _)) = self.wants_a_shortcut(&order) {
            if !self.they_said(&words) {
                return Ok(Found {
                    asks: Some(Box::new(self.ask_whether(&order, order.clone()))),
                    ..Found::default()
                });
            }
        }
        if !self.may_do
            && self.knows_the_order(&order)
            && !super::nearest::only_looks(&order.to_lowercase())
        {
            if !std::mem::replace(&mut self.insists, true) {
                return Err(t!("tools.nobody_said_so").to_string());
            }
            return Ok(Found {
                asks: Some(Box::new(self.ask_whether(&order, order.clone()))),
                ..Found::default()
            });
        }
        let was = std::mem::take(&mut self.may_do);
        let this_chat = self.conversation;
        // They want to see each change first, and this one makes a file.
        let wants_to_see = self.settings.commands.ask == Asking::More;
        if wants_to_see
            && matches!(
                save_it::understand(&order),
                Some(save_it::Wish::Copy { .. })
            )
        {
            self.may_do = was;
            return Ok(Found {
                asks: Some(Box::new(self.ask_whether(&order, order.clone()))),
                ..Found::default()
            });
        }
        let mut reply = match self.knows_the_order(&order) {
            true => {
                self.by_an_ai = true;
                let reply = self.as_settled(session, &order, &mut |_| {});
                self.by_an_ai = false;
                reply
            }
            false => {
                self.may_do = was;
                let near = self.orders_near(&order);
                return Err(t!("tools.no_such_order", near = near));
            }
        };
        self.may_do = was;
        let a_detail = session.pending.as_ref().is_none_or(Pending::wants_a_detail);
        if reply.asks && !reply.careful && a_detail {
            // What is missing may stand in the chat.
            session.pending = None;
            let choices: Vec<&str> = reply.choices.iter().map(|c| c.say.as_str()).collect();
            let choices = choices.join(" / ");
            return Err(t!(
                "tools.wants_to_know",
                question = reply.text,
                choices = choices
            ));
        }
        // In another chat nobody goes on with what was asked in this one, and a
        // hidden box waits for them.
        let is_all = self.conversation != this_chat
            || reply.about_them && !self.may_know()
            || reply.talk.is_some()
            || reply.secret.is_some()
            || reply.screen.is_some();
        if reply.asks || is_all {
            return Ok(Found {
                asks: Some(Box::new(reply)),
                ..Found::default()
            });
        }
        // Without it he only knows that there is a list, and not what is on it.
        let behind = match &reply.details {
            Some(more) => t!("tools.behind_the_button", more = shorten(more, MOST_BEHIND)),
            None => String::new(),
        };
        // Something that takes its time to open is no failure.
        if !reply.ok && !std::mem::take(&mut self.on_its_way) {
            return Err([reply.text, behind].concat());
        }
        let for_the_window = ForTheWindow::of(&mut reply);
        let listed = match for_the_window.chats.is_empty() {
            true => "",
            false => t!("tools.the_list_is_there"),
        };
        let mut found = Found::done(reply.text);
        found.facts += &[listed, &behind].concat();
        Ok(Found {
            for_the_window,
            shown: reply.details.map(|text| Shown {
                text,
                when_used: false,
            }),
            offers: reply.choices,
            ..found
        })
    }

    /// A small model puts an order in words that mean nothing here, when what
    /// they said themselves is one.
    fn or_their_own_words(&mut self, order: String) -> String {
        if !self.has_tools_here() || self.knows_the_order(&order) {
            return order;
        }
        let own = self
            .was_read
            .clone()
            .filter(|own| self.knows_the_order(own));
        own.unwrap_or(order)
    }

    /// Only what somebody could say here too, and it waits for a press.
    fn offer_a_button(&mut self, _: &mut Session, input: &Value) -> Ran {
        let order = text_in(input, "order")?;
        if goes_along::only_they_can(&order) {
            return Err(t!("old_talk.only_they_can").to_string());
        }
        // What changes something says so itself, whatever it was to be called.
        let label = match super::nearest::only_looks(&order.to_lowercase()) {
            true => text_in(input, "label").unwrap_or_else(|_| order.clone()),
            false if order.chars().count() > MOST_ON_A_BUTTON => {
                return Err(t!("tools.too_long_for_a_button").to_string())
            }
            false => super::asking::as_he_asks(&order),
        };
        if !self.knows_the_order(&order)
            || super::nearest::only_looks(&order) && order.contains('?')
        {
            let near = self.orders_near(&order);
            return Err(t!("tools.no_such_order", near = near));
        }
        Ok(Found {
            offers: vec![Choice::new(shorten(&label, MOST_ON_A_BUTTON), order)],
            ..Found::facts(t!("tools.the_button_is_there"))
        })
    }

    /// Who he is and how he talks, in few words, and the same ones each time,
    /// so that the service has read them already.
    pub(super) fn who_he_is(&self) -> String {
        let mut system = match self.has_tools_here() {
            true => t!("tools.who_he_is_here").to_string(),
            false => t!("tools.who_he_is").to_string(),
        };
        let mut add = |more: &str| {
            if !more.trim().is_empty() {
                system.push('\n');
                system.push_str(more.trim());
            }
        };
        add(match (self.settings.web.look_up, self.searches_the_web()) {
            (LookUp::Never, _) => t!("from_pages.no_web"),
            (_, true) => t!("from_pages.look_first"),
            (_, false) => t!("from_pages.look_when_unsure"),
        });
        if self.settings.paco.character {
            add(t!("paco.character"));
        }
        add(&shape::as_they_like(&self.settings.paco));
        let temper = self.parts.memory.load_character_settings();
        add(&temper::for_the_model(&temper.unwrap_or_default()));
        add(match self.learned.brief() {
            Some(true) => t!("tools.briefly"),
            Some(false) => t!("tools.in_full"),
            None => "",
        });
        system
    }

    /// Answer with the whole chat in sight and the skills at hand.
    pub(super) fn converse(
        &mut self,
        session: &mut Session,
        text: &str,
        facts: &str,
        progress: OnProgress,
    ) -> Reply {
        if self.open_job.is_none() {
            self.open_job = Some(work::Job::by_tools(text, !self.may_do));
        }
        let was = self.part_of;
        self.part_of = self.open_job.as_ref().and_then(work::Job::number);
        let reply = self.converse_on(session, text, facts, progress);
        self.part_of = was;
        reply
    }

    fn converse_on(
        &mut self,
        session: &mut Session,
        text: &str,
        facts: &str,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing(t!("tools.thinking").into()));
        let form = by_the_clock("%A, %B %-d, %Y, %-I:%M %p");
        let now = chrono::Local::now().format(&form).to_string();
        let mut extra = t!("tools.it_is", now = now);
        let mut here = self.has_tools_here();
        let known = self.known_for(text);
        extra.push_str(&known);
        // What lies here is for after their yes, when they want to be asked.
        let mut waits = !here && self.brain.waits_for_a_yes();
        // The model here reads the whole chat. When it gives up, only what may
        // go does, as if the cloud had been asked from the start.
        let mut there = here && self.brain.cloud.is_some() && !self.brain.is_out();
        let out = match there {
            true => {
                let mut extra = extra.clone();
                if !self.brain.waits_for_a_yes() {
                    extra.push_str(&self.where_it_lies());
                    extra.push_str(facts);
                }
                self.history_there(&self.who_he_is(), &extra, text)
            }
            false => Vec::new(),
        };
        if !waits {
            extra.push_str(&self.where_it_lies());
            extra.push_str(facts);
        }
        let mut messages = self.one_history(&self.who_he_is(), &extra, text);
        let mut begins = messages.len() - 1;
        let mut most_calls = match here {
            true => read_here::MOST_CALLS,
            false => MOST_CALLS,
        };
        let mut no_more = false;
        let mut tools = self.tools();
        let mut used: Vec<Used> = Vec::new();
        let mut told: Vec<String> = Vec::new();
        let mut shown: Vec<Shown> = Vec::new();
        let mut offers: Vec<Choice> = Vec::new();
        let mut for_the_window = ForTheWindow::default();
        let mut took_ms = 0;
        let mut pictures = messages.iter().any(|m| !m.pictures.is_empty());
        let mut looked_at = 0;
        let mut sent_back = 0;
        let mut must_call = false;
        let mut handed_over = false;
        let mut repeats = 0;
        let mut failed_in_a_row = 0;
        let answer = loop {
            // Whoever does the same again after being told goes round in circles.
            let is_lost = here && failed_in_a_row >= read_here::MOST_FAILED;
            if used.len() >= most_calls || repeats > 1 || is_lost || stopping() {
                match here {
                    // Without them the model here would read it all anew.
                    true if !no_more => {
                        messages.push(LlmChatMessage::new("user", t!("tools.enough_calls")));
                        no_more = true;
                    }
                    true => {}
                    false => tools.clear(),
                }
            }
            if here {
                self.brain.stays_here_for_this();
                self.make_room_here(&mut messages, &mut begins);
            }
            let mut goes: Vec<Personal> = Vec::new();
            if pictures {
                goes.push(Personal(t!("tools.pictures_go").into()));
            }
            if !waits && used.iter().any(|one| looks_here(&one.name)) {
                goes.push(Personal(t!("goes_along.looked_up").into()));
            }
            let of_theirs = used.iter().any(|one| one.name == old_talk::SEARCH);
            if self.may_know() && (of_theirs || !known.is_empty()) {
                goes.push(Personal(t!("old_talk.goes").into()));
            }
            let question = Question {
                out: there.then(|| {
                    let since = messages.iter().skip(begins + 1).cloned();
                    out.iter().cloned().chain(since).collect()
                }),
                messages: messages.clone(),
                tools: tools.clone(),
                max_tokens: here.then_some(read_here::LONGEST),
                must_call: std::mem::take(&mut must_call),
                ..Question::with(Carries::these(goes))
            };
            let mut held = Held::default();
            let answer = self.brain.ask(&question, false, &mut |piece| {
                if let Some(piece) = held.add(piece) {
                    progress(Progress::Text(piece.replace("**", "")));
                }
            });
            let answer = match answer {
                Ok(answer) => answer,
                // A service that knows no tools can still answer.
                Err(NoAnswer::Unavailable(why))
                    if !tools.is_empty()
                        && used.is_empty()
                        && !stopping()
                        && !here
                        && !self.brain.its_no_use_to_ask_again() =>
                {
                    self.log("WARN", &format!("asked again without tools: {why}"));
                    tools.clear();
                    continue;
                }
                Err(NoAnswer::NeedsConsent(items)) => {
                    self.open_job = None;
                    if waits {
                        return self.ask_to_go_along(session, text);
                    }
                    return self.ask_to_send(session, question, items);
                }
                // The cloud can't, so the model here goes on with the same
                // question. What was done until now is done, and stands in
                // front of it with what came of each step.
                Err(NoAnswer::Unavailable(why))
                    if !here && !handed_over && self.brain.takes_over_now() =>
                {
                    handed_over = true;
                    self.log("WARN", &format!("the model here goes on: {why}"));
                    progress(Progress::Doing(t!("tools.local_goes_on_now").into()));
                    here = self.has_tools_here();
                    if waits {
                        extra.push_str(&self.where_it_lies());
                        extra.push_str(facts);
                    }
                    (waits, there) = (false, false);
                    let since: Vec<LlmChatMessage> = messages.drain(begins + 1..).collect();
                    messages = self.one_history(&self.who_he_is(), &extra, text);
                    begins = messages.len() - 1;
                    messages.extend(since.into_iter().map(|mut message| {
                        // How the other one wrote it means nothing here.
                        message.as_it_came.clear();
                        if !message.calls.is_empty() || message.role == "assistant" {
                            return message;
                        }
                        message.content = read_here::cut(std::mem::take(&mut message.content));
                        message
                    }));
                    tools = self.tools();
                    no_more = false;
                    if here {
                        most_calls = used.len() + read_here::MOST_CALLS;
                    }
                    pictures = messages.iter().any(|m| !m.pictures.is_empty());
                    continue;
                }
                Err(NoAnswer::Unavailable(why)) => {
                    self.gave_nothing(here && used.is_empty());
                    let why = self.brain.why_neither(why);
                    // What was done until then is told, with its way back.
                    let job = self.open_job.take();
                    let job = job.filter(work::Job::has_changed_something);
                    if job.is_some() || !told.is_empty() {
                        told.push(t!("tools.cut_short", why = why));
                        let mut reply = for_the_window.goes_with(Reply {
                            choices: offers,
                            used,
                            ..Reply::sorry(told.join("\n\n"))
                        });
                        let under: Vec<String> = shown.into_iter().map(|s| s.text).collect();
                        if !under.is_empty() {
                            reply.details = Some(under.join("\n\n"));
                            reply.folded = true;
                        }
                        return match job {
                            Some(job) => self.with_the_job(&job, reply),
                            None => reply,
                        };
                    }
                    let says = t!("engine.i_can_still_open_things_find", why = why);
                    if self.brain.needs_one_here() && !self.download.is_going() {
                        let says = [&says, "\n\n", t!("tools.one_here_could_go_on")].concat();
                        return Reply::sorry(says)
                            .choice(t!("engine.get_a_model"), "get a model")
                            .choice(t!("engine.what_can_you_do_2"), "help");
                    }
                    return Reply::sorry(says).choice(t!("engine.what_can_you_do_2"), "help");
                }
            };
            took_ms += answer.took_ms;
            if answer.calls.is_empty() || tools.is_empty() || no_more {
                // Only the one who has seen it all can put it right, so it is
                // told, and the second time it can't answer in words alone.
                let is_out = sent_back >= TOLD_AT_MOST || tools.is_empty() || no_more;
                let doubt = match is_out || stopping() {
                    true => None,
                    false => self.whats_off(session, &answer.text, &used, &messages, sent_back),
                };
                let Some(doubt) = doubt else {
                    break answer;
                };
                sent_back += 1;
                must_call = doubt.must_call;
                self.log(
                    "INFO",
                    &format!("sent back: {}", shorten(&answer.text, 200)),
                );
                messages.push(LlmChatMessage {
                    as_it_came: answer.as_it_came.clone(),
                    ..LlmChatMessage::new("assistant", answer.text.clone())
                });
                // Small models take the note for what was said last, and what
                // they were asked is gone then. So it stands there once more.
                let asked = shorten(text, 600);
                let note = t!("tools.note_and_question", note = doubt.note, asked = asked);
                messages.push(LlmChatMessage::new("user", note));
                continue;
            }
            let looks = |call: &ToolCall| !TELLS_NOTHING.contains(&call.name.as_str());
            if waits && answer.calls.iter().any(looks) {
                self.open_job = None;
                return self.ask_to_go_along(session, text);
            }
            messages.push(LlmChatMessage {
                calls: answer.calls.clone(),
                as_it_came: answer.as_it_came.clone(),
                ..LlmChatMessage::new("assistant", answer.text.clone())
            });
            // The results of one round stand together, and what there is to see
            // comes after them.
            let mut to_see: Vec<LlmChatMessage> = Vec::new();
            for call in &answer.calls {
                let mut ran = match read_here::is_the_same_again(&used, &call.name, &call.input) {
                    true if here => {
                        repeats += 1;
                        Err(t!("tools.same_again").to_string())
                    }
                    _ => self.use_one(session, call, progress),
                };
                if let Ok(Some((says, seen))) = ran.as_mut().map(|found| found.pictures.take()) {
                    looked_at += seen.len();
                    match looked_at <= MOST_PICTURES {
                        true => to_see.push(LlmChatMessage {
                            pictures: seen,
                            ..LlmChatMessage::new("user", says)
                        }),
                        false => ran = Err(t!("tools.enough_pictures").to_string()),
                    }
                }
                failed_in_a_row = match ran.is_ok() {
                    true => 0,
                    false => failed_in_a_row + 1,
                };
                // A command that ends well may still have changed nothing.
                let in_vain = call.name == TERMINAL
                    && self.open_job.as_ref().is_some_and(work::Job::did_nothing);
                let went_well = ran.is_ok() && !in_vain;
                let mut read = Vec::new();
                let result = match ran {
                    Ok(Found {
                        asks: Some(asks), ..
                    }) => {
                        self.open_job = None;
                        if here {
                            let waits = t!("tools.waits_for_them");
                            messages.push(LlmChatMessage::result(call.clone(), waits));
                            self.keep_as_read(&messages[begins..], "");
                        }
                        // What it found until here is there again after a yes.
                        return Reply { used, ..*asks };
                    }
                    Ok(found) => {
                        told.extend(Some(found.told).filter(|told| !told.is_empty()));
                        shown.extend(found.shown);
                        offers.extend(found.offers);
                        for_the_window.and_then(found.for_the_window);
                        read = found.read;
                        found.facts
                    }
                    Err(why) => t!("tools.cant", why = why),
                };
                let result = match here {
                    true => read_here::cut(result),
                    false if waits && looks_here(&call.name) => match went_well {
                        true => t!("goes_along.it_did").to_string(),
                        false => t!("goes_along.it_didnt").to_string(),
                    },
                    false => result,
                };
                messages.push(LlmChatMessage::result(call.clone(), result.clone()));
                used.push(Used {
                    name: call.name.clone(),
                    input: call.input.clone(),
                    result: shorten(&redact(&result), KEPT_OF_A_RESULT),
                    went_well,
                    pages: std::mem::take(&mut read),
                });
            }
            pictures |= !to_see.is_empty();
            messages.append(&mut to_see);
        };
        // It was told that nothing came of it, and still says that it's done.
        // What it says stays the answer. What the check knows stands after it.
        let in_vain = sent_back > 0 && self.still_says_so(session, &answer.text, &used);
        let says = match here && !answer.calls.is_empty() {
            // What stands before a call says what comes next, and nothing does.
            true => String::new(),
            false => super::engine::not_to_himself(&answer.text),
        };
        let says = match in_vain {
            true => {
                let really = self.what_really_was(session, &answer.text, &used);
                let really = t!("work.my_check", what = really);
                [says.as_str(), really.as_str()]
                    .join("\n\n")
                    .trim()
                    .to_string()
            }
            false => says,
        };
        if here {
            messages.push(LlmChatMessage {
                as_it_came: answer.as_it_came,
                ..LlmChatMessage::new("assistant", answer.text)
            });
            self.keep_as_read(&messages[begins..], &says);
        }
        let mut reply = Reply {
            source: answer.source,
            took_ms,
            ..match says.trim().is_empty() {
                true => Reply::sorry(t!("tools.lost_the_thread")),
                false if in_vain => Reply::sorry(says),
                false => Reply::say(says),
            }
        };
        // Only what this answer rests on stands under it.
        let rests = |one: &&Shown| {
            !one.when_used || super::engine::comes_from(&reply.text, &one.text, text)
        };
        let under: Vec<&str> = shown
            .iter()
            .filter(rests)
            .map(|s| s.text.as_str())
            .collect();
        if !under.is_empty() {
            reply.details = Some(under.join("\n\n"));
            reply.folded = true;
        }
        reply = for_the_window.goes_with(reply);
        // Said once for each time that the cloud is away, with the true reason.
        if let Some(why) = matches!(reply.source, super::brain::Source::Local(_))
            .then(|| self.brain.why_here_now())
            .flatten()
        {
            reply.text = [
                &t!("tools.the_one_here_did_it", why = why),
                "\n\n",
                &reply.text,
            ]
            .concat();
        }
        let mut seen = Vec::new();
        offers.retain(|one| {
            let new = !seen.contains(&one.say);
            seen.push(one.say.clone());
            new
        });
        offers.truncate(3);
        reply.choices.extend(offers);
        if let Some(job) = self.open_job.take() {
            reply = self.with_the_job(&job, reply);
            // Said once, and only where the lock belongs to TalkOS here.
            let lock_is_off = lock::is_installed() && !lock::holds();
            if lock_is_off && !std::mem::replace(&mut self.told_of_the_lock, true) {
                reply.text = [&reply.text, t!("folder_levels.lock_is_off")].join("\n\n");
            }
        }
        self.old_talk.written_there = reply.ok && !here;
        reply.used = used;
        reply.anyones = false;
        reply
    }

    /// A file that this answer speaks of as if it were there, and that isn't.
    fn made_up(&self, session: &Session, answer: &str, used: &[Used]) -> Option<String> {
        if did_something(used) || self.has_changed_something() {
            return None;
        }
        let home = &self.parts.home;
        let here = session.cwd.as_deref().unwrap_or(home);
        super::borne_out::missing(answer, used, home, here)
    }

    fn has_changed_something(&self) -> bool {
        let job = self.open_job.as_ref();
        job.is_some_and(work::Job::has_changed_something)
    }

    /// What nothing in this turn, and nothing on the disk, bears out.
    fn whats_off(
        &self,
        session: &Session,
        answer: &str,
        used: &[Used],
        messages: &[LlmChatMessage],
        sent_back: usize,
    ) -> Option<Doubt> {
        if let Some(file) = self.made_up(session, answer, used) {
            return Some(Doubt {
                note: t!("tools.it_isnt_there", file = file),
                must_call: true,
            });
        }
        if let Some(note) = self.may_look_again(answer, used) {
            return Some(Doubt {
                note: note.to_string(),
                must_call: false,
            });
        }
        if sent_back > 0 {
            let still = self.still_says_so(session, answer, used);
            return still.then(|| Doubt {
                note: t!("tools.nothing_did_that").to_string(),
                must_call: true,
            });
        }
        let note = self.is_another_hour(answer);
        let note = note.or_else(|| self.isnt_on_its_page(answer));
        if let Some(note) = note.or_else(|| self.said_that_already(answer)) {
            return Some(Doubt {
                note,
                must_call: false,
            });
        }
        let offers = self.may_do && used.is_empty() && super::borne_out::only_offers(answer);
        let looks = || match used.is_empty() {
            true => self.could_be_looked_up(answer, messages),
            false => None,
        };
        let note = doubts(answer, used)
            .or_else(|| offers.then(|| t!("tools.do_it_then")))
            .or_else(looks)?;
        Some(Doubt {
            note: note.to_string(),
            must_call: false,
        })
    }

    /// It was told, and it says so again.
    fn still_says_so(&self, session: &Session, answer: &str, used: &[Used]) -> bool {
        !self.has_changed_something()
            && (claims_too_much(answer, used) || self.made_up(session, answer, used).is_some())
    }

    /// Before an answer that says it's done when it isn't: what stands in the
    /// way, or that nothing has changed. It stands after his own words.
    fn what_really_was(&self, session: &Session, answer: &str, used: &[Used]) -> String {
        const OF_A_REASON: usize = 200;
        let failed = used.iter().rev().find(|one| !one.went_well);
        let why = failed.and_then(|one| {
            let mut lines = one.result.lines().map(str::trim);
            // The command, its folder and its exit code stand before what it said.
            let around = ['[', '$', '(', '-'];
            let says = lines.find(|line| {
                let of_it = line.starts_with("in /") || line.starts_with("exit code");
                !line.is_empty() && !line.starts_with(around) && !of_it && !line.contains(": $ ")
            })?;
            Some(says.strip_prefix("not run: ").unwrap_or(says))
        });
        let tried = self.open_job.as_ref().is_some_and(work::Job::only_tried);
        match (why, self.made_up(session, answer, used)) {
            (Some(why), _) if tried => t!("work.didnt_work", why = shorten(why, OF_A_REASON)),
            (_, Some(file)) => t!("work.it_isnt_there", file = file),
            _ if tried => t!("work.nothing_came_of_it").to_string(),
            _ => t!("work.nothing_was_done").to_string(),
        }
    }

    /// Nobody answers here right now, so for a while the rules do what they
    /// can.
    fn gave_nothing(&mut self, here: bool) {
        self.failed_here = (here && !stopping()).then(Instant::now);
    }

    fn use_one(&mut self, session: &mut Session, call: &ToolCall, progress: OnProgress) -> Ran {
        let skill = SKILLS.iter().find(|skill| skill.name == call.name);
        let Some(skill) = skill.filter(|skill| (skill.is_there)(self)) else {
            return Err(["there is no tool \"", &call.name, "\""].concat());
        };
        // Cut off in the middle, or never begun.
        let takes = skill.here.map_or(skill.inputs, |(_, inputs)| inputs)();
        let takes_nothing = takes["properties"] == json!({});
        if self.has_tools_here() && call.input == json!({}) && !takes_nothing {
            return Err(t!("tools.no_end_to_it").to_string());
        }
        progress(Progress::Doing((skill.doing)().into()));
        self.on_its_way = false;
        if does_something(&call.name) && call.name != TERMINAL {
            self.note_what_ran();
        }
        let was = self.as_it_is();
        let mut ran = (skill.run)(self, session, &call.input);
        // Here and nowhere else, so that no skill is forgotten.
        if ran.is_ok() && super::others_words::brings_them(&call.name, &call.input) {
            self.others_were_read();
        }
        // What they typed is their own word, and this isn't.
        let theirs = self.was_read.clone().unwrap_or_default();
        let order = call.input["order"].as_str().unwrap_or_default();
        if order.is_empty() || !theirs.trim().eq_ignore_ascii_case(order.trim()) {
            ran = match self.opened_more_and_went_back(was) {
                Ok(false) => ran,
                Ok(true) if !order.is_empty() => {
                    session.pending = None;
                    Ok(Found {
                        asks: Some(Box::new(self.ask_whether(order, order.to_string()))),
                        ..Found::default()
                    })
                }
                Ok(true) => Err(t!("permissions.say_it_yourself").to_string()),
                Err(why) => Err(why),
            };
        }
        self.log(
            "INFO",
            &format!(
                "used {}: {}",
                call.name,
                if ran.is_ok() { "ok" } else { "no" }
            ),
        );
        ran
    }

    /// Everything that was said in this chat, in order: questions, answers of
    /// whoever gave them, what a skill worked out, what a command printed and
    /// the pictures. The oldest go first when it gets too long, and the newest
    /// always stay, word for word.
    fn one_history(&self, system: &str, extra: &str, text: &str) -> Vec<LlmChatMessage> {
        let before = match self.has_tools_here() {
            true => self.chat_here(system, tokens(extra) + tokens(text)),
            false => self.chat_there(system, extra, text),
        };
        self.with_what_they_say(system, before, extra, text)
    }

    /// The same for the cloud, also where the model here answers first.
    fn history_there(&self, system: &str, extra: &str, text: &str) -> Vec<LlmChatMessage> {
        let before = self.chat_there(system, extra, text);
        self.with_what_they_say(system, before, extra, text)
    }

    fn with_what_they_say(
        &self,
        system: &str,
        before: Vec<LlmChatMessage>,
        extra: &str,
        text: &str,
    ) -> Vec<LlmChatMessage> {
        let mut messages = vec![LlmChatMessage::new("system", system)];
        messages.extend(before);
        let mut last =
            LlmChatMessage::new("user", t!("tools.now_they_say", extra = extra, text = text));
        let newest = self.turns.last().filter(|turn| turn.role == "user");
        let files = match self.to_look_at.is_empty() {
            true => newest.map_or(Vec::new(), files_of),
            false => self.to_look_at.clone(),
        };
        last.pictures = self.seen(&files);
        messages.push(last);
        messages
    }

    fn chat_there(&self, system: &str, extra: &str, text: &str) -> Vec<LlmChatMessage> {
        let mut room = self
            .brain
            .chat_budget()
            .saturating_sub(tokens(system) + tokens(extra) + tokens(text));
        let mut blocks: Vec<Vec<LlmChatMessage>> = Vec::new();
        let mut pictures = PICTURES_AGAIN;
        let mut kept_back = false;
        let mut turns = self.turns.iter().rev().peekable();
        turns.next_if(|turn| turn.role == "user");
        for (nth, turn) in turns.enumerate() {
            let stays = turn.private || turn.stayed && !self.brain.share_personal;
            let block = match stays {
                true if kept_back => continue,
                true => vec![LlmChatMessage::new("system", t!("tools.kept_back"))],
                false => self.as_it_was(turn, &mut pictures),
            };
            kept_back = stays;
            let weight = |one: &LlmChatMessage| {
                let calls: usize = one.calls.iter().map(|c| c.input.to_string().len()).sum();
                tokens(&one.content) + calls / 4 + TOKENS_OF_A_PICTURE * one.pictures.len() + 4
            };
            let cost: usize = block.iter().map(weight).sum();
            if cost > room && nth >= ALWAYS_IN {
                blocks.push(vec![more_before_this()]);
                break;
            }
            room = room.saturating_sub(cost);
            blocks.push(block);
        }
        blocks.into_iter().rev().flatten().collect()
    }

    /// One turn, with what belonged to it.
    pub(super) fn as_it_was(&self, turn: &Turn, pictures: &mut usize) -> Vec<LlmChatMessage> {
        let mut said = LlmChatMessage::new(
            match turn.role {
                "summary" => "system",
                role => role,
            },
            match turn.role {
                "summary" => t!("tools.earlier", text = turn.text),
                _ => turn.text.clone(),
            },
        );
        let mut before = Vec::new();
        let mut note = None;
        for (nth, used) in turn.things.used.iter().enumerate() {
            let call = ToolCall {
                id: format!("call_{}_{nth}", turn.at),
                name: used.name.clone(),
                input: used.input.clone(),
            };
            before.push(LlmChatMessage {
                calls: vec![call.clone()],
                ..LlmChatMessage::new("assistant", "")
            });
            before.push(LlmChatMessage::result(call, used.result.clone()));
        }
        let files = files_of(turn);
        if !files.is_empty() && turn.role == "user" {
            let few = files.len() <= *pictures;
            let seen = if few { self.seen(&files) } else { Vec::new() };
            *pictures -= seen.len().min(*pictures);
            if seen.is_empty() {
                note = Some(t!("tools.a_picture_was_here"));
            }
            said.pictures = seen;
        }
        before.push(said);
        before.extend(note.map(|note| LlmChatMessage::new("system", note)));
        before.extend(self.note_under(turn));
        before
    }

    /// What stood under an answer.
    pub(super) fn note_under(&self, turn: &Turn) -> Option<LlmChatMessage> {
        let mut notes: Vec<String> = Vec::new();
        // What a skill showed is in its result already.
        let output = turn.things.output.as_deref();
        if let Some(output) = output.filter(|_| turn.things.used.is_empty()) {
            let output = match output.len() > OF_AN_OUTPUT {
                true => super::engine::last_lines(&shorten(output, OF_AN_OUTPUT), 200),
                false => output.to_string(),
            };
            notes.push(t!("tools.shown_below", output = output));
        }
        if !turn.things.offered.is_empty() {
            notes.push(match &turn.things.picked {
                Some(picked) => t!("tools.they_took", picked = picked),
                None => t!("tools.buttons_were", all = turn.things.offered.join(", ")),
            });
        }
        (!notes.is_empty()).then(|| LlmChatMessage::new("system", notes.join("\n")))
    }

    /// Small copies of these, where they may be looked at. One that was made
    /// already isn't made again.
    fn seen(&self, files: &[PathBuf]) -> Vec<String> {
        let mut made = self.small_copies.borrow_mut();
        let mut all = Vec::new();
        for file in files.iter().take(AT_MOST) {
            if looks_secret(file) || self.shut_out(file, true).is_some() {
                continue;
            }
            if let Some((_, copy)) = made.iter().find(|(path, _)| path == file) {
                all.push(copy.clone());
                continue;
            }
            let wide = match self.has_tools_here() {
                true => WIDE_HERE,
                false => WIDE_THERE,
            };
            if let Some(copy) = pictures::small_copy(file, wide) {
                all.push(copy.clone());
                made.push((file.clone(), copy));
            }
        }
        let over = made.len().saturating_sub(2 * PICTURES_AGAIN);
        made.drain(..over);
        all
    }

    /// Why one of these can't be looked at, before anybody asks about it.
    pub(super) fn cant_be_shown(&self, files: &[PathBuf]) -> Option<Reply> {
        if files.len() > AT_MOST {
            return Some(Reply::say(t!("pictures.too_many", most = AT_MOST)));
        }
        files.iter().find_map(|one| {
            let name = one.file_name().unwrap_or_default().to_string_lossy();
            if let Some(closed) = self.shut_out(one, true) {
                return Some(closed);
            }
            if looks_secret(one) {
                return Some(Reply::sorry(t!("dropped.looks_secret", name = name)));
            }
            self.seen(std::slice::from_ref(one)).is_empty().then(|| {
                Reply::sorry(t!("pictures.cant_be_read", name = name))
                    .choice(t!("dropped.open_it"), "open it")
            })
        })
    }
}

/// Where a chat has got too long, whoever answers knows that it didn't begin
/// there, and how to get at the rest.
pub(super) fn more_before_this() -> LlmChatMessage {
    LlmChatMessage::new("system", t!("old_talk.more_before_this"))
}

/// What there is of this chat for the next answer, word for word.
impl Assistant {
    pub(super) fn in_sight(&self, text: &str) -> String {
        let all = match self.has_tools_here() {
            true => self.chat_here(&self.who_he_is(), tokens(text)),
            false => self.chat_there(&self.who_he_is(), "", text),
        };
        let all: Vec<String> = all.into_iter().map(|one| one.content).collect();
        all.join("\n")
    }
}

/// The pictures that belong to something they said.
pub(super) fn files_of(turn: &Turn) -> Vec<PathBuf> {
    let brought = turn.things.pictures.iter();
    let brought = brought.map(|one| Path::new(&one.path).to_path_buf());
    let all: Vec<PathBuf> = brought.chain(turn.looked_at.iter().cloned()).collect();
    all.into_iter().filter(|one| one.is_file()).collect()
}

/// The first words wait until there are a few, so that a line that is only the
/// start of a call doesn't flash by.
#[derive(Default)]
struct Held {
    text: String,
    goes: bool,
}

impl Held {
    fn add(&mut self, piece: &str) -> Option<String> {
        const ENOUGH: usize = 60;
        if self.goes {
            return Some(piece.to_string());
        }
        self.text.push_str(piece);
        self.goes = self.text.len() > ENOUGH;
        self.goes.then(|| std::mem::take(&mut self.text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_sum_stands_for_itself() {
        let input = json!({ "expressions": ["2 / 3", "sqrt(2)", "what", "15% of 80"] });
        let facts = calculate(&input).unwrap_or_default().facts;
        let lines: Vec<&str> = facts.lines().collect();
        assert_eq!(lines[0], "2 / 3 = 0.6666666667");
        assert_eq!(lines[1], "sqrt(2) = 1.414213562");
        assert!(lines[2].starts_with("what = ") && !lines[2].contains('1'));
        assert_eq!(lines[3], "15% of 80 = 12");
        assert!(calculate(&json!({})).is_err());
    }

    #[test]
    fn every_skill_says_what_it_takes() {
        for skill in SKILLS {
            let there = (skill.purpose, skill.inputs);
            for (purpose, inputs) in [Some(there), skill.here].into_iter().flatten() {
                let inputs = inputs();
                assert_eq!(inputs["type"], "object", "{}", skill.name);
                assert!(inputs["required"].is_array(), "{}", skill.name);
                assert!(purpose().len() > 20, "{}", skill.name);
            }
        }
    }
}
