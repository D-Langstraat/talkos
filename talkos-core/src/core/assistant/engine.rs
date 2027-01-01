//! The assistant: takes what someone said and answers it.
//!
//! Work goes to the cheapest step that can do it: the plain-language rules,
//! then the built-in answers, then what search finds, then the model on this
//! computer, and the cloud last and only when it is switched on. Each reply
//! says which step it came from and how long it took.
//!
//! Nothing that changes the computer happens on a model's word. Commands are
//! rated by their text, and whatever could lose work waits for a clear yes.

use crate::t;
use serde_json::json;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use super::abilities;
use super::about::{self, About};
use super::again::{self, Acted};
use super::app_notices;
use super::around;
use super::asking;
use super::asks;
use super::back_then;
use super::backup;
use super::bash_or_talk::{self, Read};
use super::bookmarks;
use super::brain::{Brain, NoAnswer, Question, Source, StillDown, Task, Trouble};
use super::browser;
use super::changed;
use super::chats;
use super::clock;
use super::cloud_voice::KeyFor;
use super::commands::{self, See};
use super::computer_name;
use super::copying;
use super::desktop_words;
use super::diagnose::{self, Diagnosis};
use super::did_that;
use super::dns;
use super::documents;
use super::dress;
use super::episodes;
use super::everyday;
use super::explain::{self, Evidence};
use super::few_words;
use super::finish;
use super::firewall;
use super::firmware;
use super::folder_levels;
use super::gate::{CloudModel, Gate, Personal, ALOUD};
use super::get_model::{Download, Places};
use super::get_picture;
use super::goes_along;
use super::hot_keys;
use super::housekeeping;
use super::icon_sizes;
use super::icons;
use super::in_use;
use super::installers;
use super::intent::Approval;
use super::intent::{Fact, FileChange, FileRequest, Intent, What};
use super::launch;
use super::layouts;
use super::learned::{Care, KeptAs, Learned, Lesson};
use super::logs;
use super::look;
use super::looked_up;
use super::make::{self, Making, NewPaper, Tree};
use super::meant::{self, Before};
use super::menu;
use super::mic_button;
use super::my_data;
use super::names;
use super::networks;
use super::news;
use super::night_light;
use super::old_chats;
use super::old_talk;
use super::open_key;
use super::open_parts;
use super::own_desktop;
use super::own_parts;
use super::pieces;
use super::place;
use super::places;
use super::players;
use super::playing;
use super::power_mode;
use super::private_chat::{self, Later};
use super::read_in;
use super::read_page;
use super::reads_at_once;
use super::real_names::{self, Real};
use super::recipes;
use super::relabel;
use super::removing;
use super::reply::{Choice, Progress, Reply};
use super::resolution;
use super::running;
use super::runs_on;
use super::safe::Cover;
use super::said_as;
use super::said_at::{self, Said, Things};
use super::said_before;
use super::same_name;
use super::schedule;
use super::searching;
use super::self_test;
use super::sends;
use super::set_now;
use super::settings;
use super::setup_screen;
use super::setups::{self, Item, Setups, Thing, Wish};
use super::shape;
use super::shortcuts;
use super::slips;
use super::snapshots;
use super::sound_devices;
use super::speaking_up::{self, Topic};
use super::speaks;
use super::speech::{self, Speaker};
use super::stays;
use super::suggest;
use super::teach;
use super::temper;
use super::the_file::Found as FoundFiles;
use super::thinking;
use super::time_zone;
use super::timer;
use super::to_do;
use super::told;
use super::typed_in;
use super::understand::{all_of_a_kind, exactly, kind_of, understand};
use super::update_rows::{self, Which};
use super::voice;
use super::was_busy;
use super::whereis;
use super::which_one;
use super::why;
use super::wifi_password;
use super::windows::{self, Move};
use super::work::Job;
use super::workspaces;
use super::yes_or_no::{self, Answer};
pub(super) use super::yes_or_no::{confirmation, Confirmation};
use super::{after_drop, close_button, save_it, tools_tab};
use super::{asked_first, beside_time, drawn_here, going, help_menu, one_password, permissions};
use crate::core::ai_router::LlmChatMessage;
use crate::core::boxes;
use crate::core::canon::resolver::CanonResolver;
use crate::core::capture::RuntimeLogCapture;
use crate::core::characters::CharacterRegistry;
use crate::core::desktop::apps::{self, App, Found};
use crate::core::desktop::panels;
use crate::core::desktop::preferences::{self, Ask, To};
use crate::core::desktop::spoken_key;
use crate::core::desktop::{begun, Desktop, Level, PowerAction, SystemAction};
use crate::core::exec::always::{self, Allowed, Always, Spot};
use crate::core::exec::consent::{must_ask, Agreed, Approved, Asking};
use crate::core::exec::copies::{Copies, Without};
use crate::core::exec::floor::{Fallen, Floor};
use crate::core::exec::how_far::how_far;
use crate::core::exec::journal::{self, Journal, Record};
use crate::core::exec::lexer;
use crate::core::exec::lock;
use crate::core::exec::mistakes::{better_form, known_mistake};
use crate::core::exec::packages::{without_noise, Updated};
use crate::core::exec::plan::{quote, Plan, PlanResult};
use crate::core::exec::preflight::{self, Problem, World};
use crate::core::exec::right_name;
use crate::core::exec::runner::{Outcome, Runner};
use crate::core::exec::safety::{self, Risk};
use crate::core::exec::situation::Situation;
use crate::core::exec::syntax;
use crate::core::exec::their_shell;
use crate::core::exec::whole_screen;
use crate::core::exec::{one_job, runner};
use crate::core::files::find::{self, Hit, Kind, Query};
use crate::core::files::index::FileIndex;
use crate::core::frustrations::Frustrations;
use crate::core::keep;
use crate::core::keys::{self, Secret};
use crate::core::memory::{as_in_json, MemoryCache};
use crate::core::numbers::Marks;
use crate::core::paths;
use crate::core::prompt_builder::PromptBuilder;
use crate::core::semantic_search::meaning::Embedder;
use crate::core::semantic_search::{chat_indexer, SemanticSearchService};
use crate::core::settings::{
    AiMode, CloudSettings, Housekeeping, Keep, Settings, Showing, Typos, VoiceSettings,
};
use crate::core::settings_file;
use crate::core::stores;
use crate::core::system_record::SystemRecord;
use crate::core::text::shorten;
use crate::core::theme::Theme;
use crate::core::timers::{Timer, Timers};
use crate::core::todos::{Todo, Todos};
use crate::core::undo::{Change, Done, Hand, Place, PutBack, Set, UndoLog, NEWEST, OWN};
use crate::core::ways::How;

/// A fact should be quick to read; a stuck probe must not hold up the answer.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest output shown in a reply.
pub(super) const SHOWN_LINES: usize = 40;
/// So many bytes of what commands printed go to a window that opens.
const ROOM_FOR_OUTPUT: usize = 4_000_000;
/// Less room than this and the beginning of what was said says nothing.
const LEAST_OF_A_TURN: usize = 60;
/// What a step back to the settings of another day is written down as.
const ALL_SETTINGS: &str = "settings of that day";
const EMPTY_THE_TRASH: &str = "empty the trash";
/// More files than this going to the trash at once are shown first.
pub(super) const MANY_FILES: usize = 10;

pub(super) type OnProgress<'a> = &'a mut dyn FnMut(Progress);

pub type CloudFrom = dyn Fn(&CloudSettings, Option<String>) -> Option<Arc<dyn CloudModel>> + Send;

/// What the assistant works with. Tests swap in parts that only pretend.
pub struct Parts {
    pub home: PathBuf,
    pub runner: Arc<dyn Runner>,
    /// Reads the facts about this computer and account.
    pub situation: Box<dyn Fn() -> Situation + Send>,
    pub world: Box<dyn World + Send>,
    pub desktop: Arc<dyn Desktop>,
    pub apps: Box<dyn Fn() -> Vec<App> + Send>,
    /// The pages of the desktop's own settings.
    pub panels: Box<dyn Fn() -> Vec<panels::Panel> + Send>,
    pub memory: MemoryCache,
    pub journal: Journal,
    /// What was changed, and how to put it back.
    pub undo: UndoLog,
    /// Files as they were just before a job touched them.
    pub copies: Copies,
    /// What opens together.
    pub setups: Setups,
    /// Where music and films are, and how far someone got.
    pub shelf: playing::Shelf,
    /// Drives and shared folders that are connected.
    pub drives: Box<dyn Fn() -> Vec<PathBuf> + Send>,
    /// What happens at a set time.
    pub todos: Todos,
    pub timers: Timers,
    /// How the files that run this computer looked.
    pub system: SystemRecord,
    /// What needs no question any more.
    pub always: Always,
    /// Where models come from.
    pub models_from: Places,
    /// Where lists of episodes come from.
    pub episodes_from: String,
    /// The encyclopedia that things are looked up in.
    pub reads_from: String,
    /// Another place than the site's own to search the web, for tests.
    pub searches_at: Option<String>,
    /// Where free pictures come from.
    pub pictures_from: String,
    pub pictures_second: String,
    /// What was found there.
    pub looked_up: super::looked_up::LookedUp,
    /// Whether pages that a search of the web found are read whole.
    pub reads_pages: bool,
    /// The help and the manuals of this computer.
    pub manuals: super::in_manuals::Manuals,
    pub gate: Gate,
    /// Makes the way to the cloud model from the settings and the key.
    pub cloud_from: Box<CloudFrom>,
    /// Another address for the cloud voice than the real one, for tests.
    pub voice_endpoint: Option<String>,
    pub files: Option<FileIndex>,
    pub embedder: Option<Arc<dyn Embedder>>,
    /// Where TalkOS's own source code is, if it is on this computer.
    pub source_code: Option<PathBuf>,
    pub log: Option<RuntimeLogCapture>,
}

/// What the computer says about its own health.
pub(super) struct Checked {
    pub wrong: Vec<String>,
    /// Only what really answered.
    looked: Vec<&'static str>,
    pub services: Vec<String>,
    /// How many drives say that they are failing.
    pub drives: usize,
    complaints: String,
    restart: bool,
}

/// What commands said, by the command.
pub type Seen = HashMap<String, Outcome>;

/// Looks at the computer that take a while. Nobody has to wait for them, so
/// they need no assistant.
pub struct Ahead {
    commands: Vec<String>,
    runner: Arc<dyn Runner>,
    home: PathBuf,
}

impl Ahead {
    pub fn look(self) -> Seen {
        let look = |command: String| {
            let said = lock::as_one_of(whose_look(&command), || {
                self.runner.run(&command, &self.home, PROBE_TIMEOUT)
            });
            (command, said)
        };
        self.commands.into_iter().map(look).collect()
    }
}

/// Can any of these get around the lock on folders? Without a lock there is
/// nothing to ask about. Only reading a file that starts things is no way.
pub(super) fn around(plan: &Plan, risk: Risk) -> Option<lock::For> {
    if !lock::holds() {
        return None;
    }
    let all = plan.commands.iter();
    let found: Vec<lock::For> = all.filter_map(|line| lock::gets_around(line)).collect();
    match found.contains(&lock::For::Them) {
        true => Some(lock::For::Them),
        false if risk <= Risk::ReadOnly => None,
        false => {
            let changed = folder_levels::changed_by(&plan.commands, Path::new("/"));
            let theirs =
                |path: &PathBuf| path.starts_with("/usr") && !path.starts_with("/usr/local");
            let system = changed.iter().any(theirs).then_some(lock::For::ForLater);
            found.first().copied().or(system)
        }
    }
}

/// What this opens for somebody is theirs, and everything else is a look of
/// his own.
fn whose_look(command: &str) -> lock::For {
    const OPENS: &[&str] = &[
        "setsid",
        "gio open",
        "gio launch",
        "gtk-launch",
        "xdg-open",
        "systemd-run",
        "systemctl",
        "talkos-overlay",
        "dbus-send",
        "&",
    ];
    // A name of theirs stands in single quotes, and a "&" in it starts nothing.
    let without_names: String = command.split('\'').step_by(2).collect();
    match OPENS.iter().any(|one| without_names.contains(one)) {
        true => lock::For::Them,
        false => lock::For::ALook,
    }
}

/// One place someone is talking from: a terminal or the pop-up window. The
/// conversation is shared between them; a question waiting for a yes is not.
#[derive(Default)]
pub struct Session {
    /// Where commands run.
    pub cwd: Option<PathBuf>,
    /// Where a new chat starts.
    pub start: Option<PathBuf>,
    /// A command that has a better form, which was offered.
    as_typed: Option<String>,
    /// A slip was put right for this command already. One try is enough.
    put_right: bool,
    /// The same for a name that wasn't in the folder.
    pub(super) looked_for: bool,
    /// The list behind an answer in words.
    pub(super) behind: Option<String>,
    pub(super) pending: Option<Pending>,
    /// What picking a number means.
    pub(super) choices: Vec<Choice>,
    /// What stood on the buttons of the last answers, and what each did. The
    /// answers to a question aren't among them: that one is over.
    buttons: std::collections::VecDeque<Vec<Choice>>,
    /// The question that is open, as it was put.
    pub(super) question: String,
    /// A list to pick from is a question, and an "Undo" under an answer isn't.
    pub(super) asked_to_pick: bool,
    /// The rest of several asks, which waits for a question to be answered.
    pub(super) later: Vec<String>,
    /// The plan made just now, for "undo that".
    pub(super) just_planned: Option<i64>,
    /// What "explain 2" refers to.
    pub(super) results: Vec<Evidence>,
    /// Lists of episodes from a private chat, which are never written down.
    pub(super) episodes: std::collections::BTreeMap<String, episodes::ShowList>,
    /// What a password opened for this window, for a while.
    open: one_job::Kept,
    /// What was typed as Bash, before a short name in it was put in full.
    line: Option<String>,
    /// Someone sits at it, for as long as it goes on.
    pub is_a_window: bool,
    /// It came over a line that isn't the window's.
    pub is_from_elsewhere: bool,
    /// What was typed or pressed just now, letter for letter.
    heard: String,
    /// The lines of the question that just got a yes.
    said_yes_to: Vec<String>,
    /// An order in the words that he knows, and no name of a file is in it that
    /// somebody else chose. It may be several in one.
    pub(super) in_exact_words: bool,
}

impl Session {
    /// Whether the person here wrote these very lines, or saw them and said
    /// yes. A phrase that somebody taught, a schedule or a yes for always
    /// doesn't count.
    fn came_by_hand(&self, plan: &Plan) -> bool {
        let typed = self.heard.strip_prefix('$').unwrap_or(&self.heard).trim();
        let update = !plan.own_idea && snapshots::is_an_update(plan);
        update
            || plan
                .commands
                .iter()
                .all(|line| line == typed || self.said_yes_to.contains(line))
    }

    /// The words of a button that isn't on the newest answer any more.
    fn earlier_button(&self, text: &str) -> Option<String> {
        let said = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
        // One word alone says too little about which one is meant.
        if !said.contains(' ') {
            return None;
        }
        let mut all = self.buttons.iter().rev().flatten();
        let one = all.find(|c| c.label.trim_end_matches(['.', '?']).to_lowercase() == said)?;
        (one.say.to_lowercase() != said).then(|| one.say.clone())
    }

    pub fn in_folder(cwd: Option<PathBuf>) -> Self {
        Self {
            start: cwd.clone(),
            cwd,
            ..Self::default()
        }
    }
}

impl Pending {
    /// The commands that a yes is about.
    fn lines(&self) -> Vec<String> {
        match self {
            Self::Plan(plan)
            | Self::AfterInstalling(plan)
            | Self::PowerAfter(plan, _)
            | Self::Then(plan, _)
            | Self::First(plan, _)
            | Self::Room(plan, _)
            | Self::PlayAfter(plan, _) => plan.commands.clone(),
            Self::Remove(plan, trashes) => [&*plan.commands, &*trashes.commands].concat(),
            Self::Job(job) => job.waiting().map_or(Vec::new(), |p| p.commands.clone()),
            _ => Vec::new(),
        }
    }
}

/// Something that waits for a yes.
pub(super) enum Pending {
    Plan(Plan),
    /// An `rm`, and the same with the trash instead.
    Remove(Plan, Plan),
    GetModel(super::get_model::Needs),
    /// The same as a part of setting up.
    FirstModel(super::get_model::Needs),
    Power(PowerAction),
    /// These keys have a job, and get another one after a yes.
    HotKey(crate::core::desktop::combo::Combo, Option<String>),
    /// Wait until nothing else installs, and then do this.
    AfterInstalling(Plan),
    /// Do this first, and then the computer goes off or starts again.
    PowerAfter(Plan, PowerAction),
    /// Everything has another size now. Keep it?
    Size,
    /// Whether I can see their terminal.
    SeeTerminal,
    /// Read inside this folder, and then answer what they were after.
    ReadIn(PathBuf, Option<String>),
    /// Something I offered to do, as they would ask for it.
    Offered(String),
    /// The same with a name in it that someone else came up with, like that of
    /// a file. Whatever stands in the name, it is one order.
    OfferedWhole(String),
    /// Keep this many commands, or none of those there are.
    Commands(Option<Keep>),
    /// The hidden box is open, for a key.
    Key(KeyFor),
    /// A question that would take the user's own material to the cloud.
    Send {
        question: Question,
        private: bool,
    },
    /// Files with chats from elsewhere, to be read.
    OldChats(Vec<PathBuf>),
    /// It was drawn up and shown, and nothing of it has run.
    SelfTry(super::self_repair::Proposal),
    SelfChange(super::self_repair::Proposal),
    UndoSelfChange,
    /// The change with this time, and none that came after the question.
    PutBack(chrono::DateTime<chrono::Local>),
    /// What belongs to this setup?
    Setup(String),
    /// What these words should do.
    Shortcut(String),
    /// What this desktop should be called.
    DesktopName(u32),
    ForgetEverything,
    /// Several things that they told go with these words, and all were shown.
    ForgetThese(String),
    DeleteChats(super::chats::Doomed),
    Learn(Lesson),
    /// May the cloud have what fits this from older chats?
    OldTalk(String),
    /// May the cloud see what it wants to look up here?
    GoesAlong(String),
    /// Yes: in addition to what is known. No: in its place.
    AnotherOne(Lesson),
    Job(Box<Job>),
    /// Do this first, and then answer that.
    Then(Plan, String),
    /// Do this first, and then what was said.
    First(Plan, String),
    /// These settings, by the names of the record, and what they were then.
    SettingsBack(Vec<(String, String)>),
    /// Clear this away. The number is what was free before, in bytes.
    Room(Plan, u64),
    /// A request with its end still open: "rename this to ".
    Blank(String),
    /// A new document that has no name yet.
    Name(NewPaper),
    /// A new document in a folder that would have to be made.
    PaperIn(NewPaper, PathBuf),
    /// Look for music and films on this drive as well, and then play.
    LookThere(Vec<PathBuf>, Box<playing::Play>),
    /// Get the episodes of these shows from the internet, and then play.
    GetEpisodes(Vec<String>, Box<playing::Play>),
    /// Which number has this title, in the show with this name?
    WhichNumber(String, Box<playing::Play>),
    /// Do this first, and then play.
    PlayAfter(Plan, Box<playing::Play>),
    /// Something for later, with one thing left to ask.
    When(schedule::Draft),
    /// Leave the private chat, and then do this.
    LeavePrivate(String),
    /// Write this down after all, from a private chat.
    Write(super::private_chat::Later),
    /// May I look? And what was asked about it.
    Look(String),
    /// The weather, once there is a town for it.
    Town(super::weather::Ask),
    /// Folders to make, once there is a place for them.
    Tree(Tree),
    /// Windows to close, or an app to stop by force.
    Windows {
        ids: Vec<u64>,
        action: Move,
    },
}

impl Pending {
    /// Something is missing for it, and no yes.
    pub(super) fn wants_a_detail(&self) -> bool {
        matches!(
            self,
            Self::Setup(_)
                | Self::Shortcut(_)
                | Self::DesktopName(_)
                | Self::When(_)
                | Self::Town(_)
                | Self::WhichNumber(..)
                | Self::Name(_)
                | Self::Tree(_)
                | Self::Blank(_)
        )
    }
}

pub(super) struct Turn {
    pub role: &'static str,
    pub text: String,
    /// Holds something read from the user's files, logs or chats.
    pub private: bool,
    /// The cloud hasn't read it, so it doesn't go there with a later question.
    pub stayed: bool,
    /// How it was put to the model, when that was more than the text. The next
    /// question has to begin the same way, or the model reads it all again.
    pub sent: Option<String>,
    /// In seconds since 1970.
    pub at: i64,
    /// The model in the cloud that said it.
    pub cloud: Option<String>,
    pub things: Things,
    /// Pictures that were looked at for it and lie somewhere else.
    pub looked_at: Vec<PathBuf>,
    /// Where it is kept, when it is.
    pub message: Option<i64>,
    /// A question with the steps to its answer, as the model here read them.
    pub(super) as_read: Option<super::read_here::AsRead>,
    /// How much of it still goes along with the next question.
    pub(super) kept: super::reserved::Kept,
}

/// How TalkOS is set right now, for whatever shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Status {
    pub mode: AiMode,
    /// Paco says his answers out loud.
    pub speaks: bool,
    /// With the voice in the cloud.
    #[serde(default)]
    pub cloud_voice: bool,
    /// This chat is never written down.
    #[serde(default)]
    pub private: bool,
    /// Which conversation this is. Another one means a clean start.
    #[serde(default)]
    pub conversation: Option<i64>,
    #[serde(default)]
    pub newest_at_bottom: bool,
    /// Hidden by whoever sits here.
    #[serde(default)]
    pub no_mic_button: bool,
    #[serde(default)]
    pub no_x_in_the_menu: bool,
    /// No line for what plays.
    #[serde(default)]
    pub hides_player: bool,
    /// What counts down, runs or rings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timers: Vec<Timer>,
    /// The clock of this desktop goes to 24.
    #[serde(default)]
    pub counts_to_24: bool,
    /// Where commands run, when that isn't the home folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

/// So many things that could be forgotten stand on buttons.
const MOST_ON_BUTTONS: usize = 5;

impl Status {
    /// What the settings alone say, so that a window looks right from its
    /// first moment, before there is anyone to ask.
    pub fn as_set(settings: &Settings) -> Self {
        Self {
            speaks: settings.voice.speak,
            cloud_voice: settings.voice.speak && settings.voice.cloud,
            newest_at_bottom: settings.window.newest_at_bottom,
            no_mic_button: !settings.window.shows_mic,
            no_x_in_the_menu: settings.window.no_x_in_the_menu,
            hides_player: settings.window.hides_player,
            ..Self::default()
        }
    }
}

pub struct Assistant {
    /// The newest answer and what it showed, for "copy that".
    /// Words of theirs that were taught or used last, and how many lines ago.
    pub(super) last_taught: Option<(String, u8)>,
    /// The answer has something of an older chat in it.
    pub(super) from_another_chat: bool,
    /// The ask that whatever changes now is done for.
    pub(super) part_of: Option<i64>,
    pub(super) last_answer: Option<(String, Option<String>)>,
    /// The request that was last answered from what a command printed.
    pub(super) on_the_output: Option<usize>,
    /// What I brought up by myself in the last thing I said.
    pub(super) brought_up: RefCell<Option<Topic>>,
    /// What was said about a log, so that "is that bad?" is still about it.
    verdict: Option<String>,
    /// What this "why" is about, as it was asked.
    pub(super) why_about: Option<why::About>,
    pub(super) counts_to_24: bool,
    /// That the lock on folders is off was said since this program started.
    pub(super) told_of_the_lock: bool,
    /// The same for a line in the settings file that can't be read.
    told_of_the_settings: std::cell::Cell<bool>,
    /// One of TalkOS's own settings was just put back.
    own_settings_went_back: bool,
    /// The cloud wasn't to see this question and what came of it.
    pub(super) said_no_to_the_cloud: bool,
    /// Something was deleted for good in this turn.
    just_emptied: bool,
    /// This request is part of the chat, and not only about the window.
    pub(super) kept_request: bool,
    /// It was picked in the menu.
    /// The to-do that the hello asked about.
    pub(super) asked_about: std::cell::Cell<Option<i64>>,
    /// " in a private Firefox window": where the next thing opens.
    pub(super) opens_in: String,
    /// What was asked, in full also when it was only a button or a number.
    pub(super) asked_for: String,
    /// The order behind this line, for when our code does it without the AI.
    did_itself: Option<String>,
    /// What opens goes to another desktop, and they stay on this one.
    pub(super) opens_elsewhere: bool,
    /// Something was started, and its window isn't there yet.
    pub(super) on_its_way: bool,
    /// What a folder did last, as the order that says the same.
    pub(super) in_an_order: Option<String>,
    /// Only a part of something was read for this answer.
    pub(super) read_in_part: bool,
    /// Something was read for this answer, a document or a page.
    pub(super) has_read: bool,
    /// The question that something was read for.
    pub(super) reads_for: Option<String>,
    /// This sign-in was looked at.
    pub(super) signed_in: bool,
    /// Started at the sign-in, and no window was there yet: what, why and
    /// since when.
    pub(super) late: Vec<(Todo, String, Instant)>,
    /// Planned for this sign-in and not open yet.
    pub(super) opens_next: VecDeque<Todo>,
    /// When someone said something last, and since when they were away before.
    pub(super) last_here: Option<chrono::DateTime<chrono::Local>>,
    /// The model read it already, and this is what it made of it.
    pub(super) settled: bool,
    /// What came out of the sum that was just asked.
    /// And how many lines ago that was.
    last_sum: Option<(f64, u8)>,
    /// What the model read last, so that nobody asks it twice.
    pub(super) was_read: Option<String>,
    /// Words in the window that got others, and at which question that was.
    pub(super) relabelled: Option<(&'static crate::core::theme::Shown, usize)>,
    pub(super) asked_so_far: usize,
    pub(super) in_a_shortcut: bool,
    /// Why nothing could be read for its meaning, and when that was tried.
    pub(super) no_meaning: Option<(Instant, String)>,
    pub(super) away_since: Option<chrono::DateTime<chrono::Local>>,
    pub(super) by_menu: bool,
    /// By a press in the window, and not by a plan whose time has come.
    pub(super) was_picked: bool,
    /// It was pressed in the settings window, and the answer goes to the chat.
    pub(super) by_a_press: bool,
    /// What stands on a button is one order, whatever name is in it.
    pub(super) on_a_button: Option<String>,
    /// An AI wants this order done. What only a press or a typed word of theirs
    /// may do, it can't.
    pub(super) by_an_ai: bool,
    /// Typed in the line of the settings menu.
    pub(super) in_the_menu: bool,
    /// A button was pressed, and what it does is known word for word. Then
    /// nothing that was said or done before changes what it means.
    pub(super) pressed: bool,
    pub(super) speaker: Speaker,
    /// This answer was said out loud on the way.
    pub(super) spoke_already: bool,
    /// A folder was put on the list with a press, and nobody read it yet.
    pub(super) has_to_read: bool,
    /// The folder that a press took off the list, for the next press.
    pub(super) just_removed: Option<String>,
    /// The slider for his voice was moved, and he says how loud that is.
    pub(super) voice_test: Option<super::cloud_voice::VoiceTest>,
    /// What carried out this request, for "show me what you ran". Only in
    /// memory, and without what TalkOS looks up for itself.
    pub(super) ran: RefCell<Vec<String>>,
    /// Commands that just ran in the user's terminals, newest last. Never
    /// written down here.
    pub(super) seen: VecDeque<Record>,
    pub(super) parts: Parts,
    pub settings: Settings,
    pub(super) brain: Brain,
    pub(super) learned: Learned,
    pub(super) turns: Vec<Turn>,
    /// The words being answered are the first ones ever said here.
    pub(super) first_words: bool,
    pub(super) conversation: Option<i64>,
    /// What was asked last, for "I meant the folder".
    pub(super) before: Option<Before>,
    /// What was done last, for "do that again".
    pub(super) acted: Option<Acted>,
    /// What he did since the start, for "why did you do that?".
    pub(super) deeds: Vec<did_that::Deed>,
    /// Why the answer that is being made goes the way it goes.
    pub(super) because: RefCell<Option<String>>,
    /// This answer was about something he did, and is no deed itself.
    pub(super) told_why: bool,
    /// Files and folders they have in front of them.
    pub(super) at_hand: super::at_hand::AtHand,
    /// Pictures for the next thing that they say.
    pub(super) brought: Vec<super::reply::InSight>,
    /// They stand beside what is said right now, so it is about them.
    pub(super) with_words: bool,
    /// What was let go over the window or the taco.
    pub(super) dropped: Option<super::dropped::Dropped>,
    /// That Ubuntu runs without add-ons was said since the start.
    told_about_add_ons: std::cell::Cell<bool>,
    /// Whether the greeting asked to see the terminal, and still waits.
    asked_for_the_terminal: std::cell::Cell<Option<bool>>,
    /// When timers were last spoken of, and which one.
    pub(super) about_timers: Option<usize>,
    pub(super) last_timer: Option<i64>,
    /// The plan or the timer that this turn made, in case it was a slip.
    pub(super) made: Option<super::meant::Made>,
    /// A question that nobody here can answer, and what could be searched for.
    pub(super) to_look_up: Option<looked_up::Wanted>,
    /// The last one that was offered. The button has only its words.
    pub(super) offered_to_look_up: Option<looked_up::Wanted>,
    /// The web page that was just read, for the next question.
    pub(super) page_read: Option<super::read_page::Read>,
    /// What else there is of the picture they got last.
    pub(super) pictures_found: Option<super::get_picture::Shown>,
    /// The same, when it was offered just before this.
    pub(super) may_look_up: Option<looked_up::Wanted>,
    /// The encyclopedia had it, or asked which one was meant.
    /// What was found on the web for the answer that is being written, and
    /// whether nothing was.
    pub(super) on_pages: Vec<super::from_pages::OnAPage>,
    /// What earlier looks in this chat found. It stays at hand, each page under
    /// the number that it had.
    pub(super) pages_before: Vec<super::from_pages::OnAPage>,
    /// The question is about TalkOS or about him, and no page knows that.
    pub(super) about_himself: bool,
    pub(super) looked_in_vain: bool,
    /// It was told that a year in its question came from nobody.
    pub(super) told_of_a_year: bool,
    /// And that its question for a search has to say what "that" is.
    pub(super) told_of_that: bool,
    /// The updates run, or did a moment ago.
    pub(super) keeps_house: bool,
    pub(super) has_seen_the_house: bool,
    /// The hello said that there is a new version.
    pub(super) said_its_new: std::cell::Cell<bool>,
    /// The hello told which folders he reads, from before that was asked.
    pub(super) says_what_he_reads: std::cell::Cell<bool>,
    /// The version that is offered brings another desktop part.
    pub(super) needs_a_new_sign_in: std::cell::Cell<bool>,
    /// To be opened, and it is an app to install.
    pub(super) to_install: Option<PathBuf>,
    /// The hello said that the system went back.
    pub(super) says_its_back: std::cell::Cell<bool>,
    /// The last hello had nothing in it that anyone has to know.
    only_small_talk: std::cell::Cell<bool>,
    /// What is done now is what a model made of a sentence.
    a_model_said_it: std::cell::Cell<bool>,
    /// The newest commands that a model wrote and that are there to be pressed.
    models_lines: RefCell<VecDeque<String>>,
    /// What was looked up ahead for the hello.
    known: RefCell<Seen>,
    /// What the greeting offered, until the first thing said after it.
    pub(super) in_the_hello: std::cell::Cell<Option<super::untouched::Offer>>,
    /// What was just said in their own words, and what I took it for. Kept
    /// for good when the next thing they say doesn't object.
    pub(super) took_it_for: Option<(String, String)>,
    /// What "again" stood for in the request that is being answered.
    pub(super) stood_for: Option<String>,
    /// What he just did, until the next line shows whether it was wanted.
    pub(super) shaky: Option<super::frustrated::Shaky>,
    /// The row about it, while it can still be put right.
    pub(super) went_wrong: Option<i64>,
    pub(super) frustrations: Frustrations,
    /// "Make the background blue", while I asked which one.
    pub(super) asked_which_background: Option<String>,
    /// The same, while I asked "did you mean".
    pub(super) offered: Option<(String, String)>,
    pub(super) suggested: suggest::Suggested,
    /// When talk ended with a question of its own, by how much was said.
    asked_in_talk: Option<usize>,
    /// The picture that was looked at last.
    pub(super) looked: Option<super::pictures::Looked>,
    /// The desktop that was left for another one last.
    pub(super) came_from: Option<(u32, usize)>,
    /// The desktop that was talked about, and when.
    pub(super) desktop_talk: Option<(u32, usize)>,
    /// It was only where something opened, so "close it" is about that.
    pub(super) desktop_in_passing: bool,
    /// What they call their desktops. `None` until the first look.
    pub(super) desktop_names: Option<Vec<String>>,
    /// What became of a command that was stopped.
    pub(super) cut_off: Option<String>,
    /// Whether a program can have a place of its own, once that was tried.
    pub(super) scopes: Option<Option<&'static str>>,
    /// How long a window may take to come.
    pub patience: std::time::Duration,
    /// How long a question waits to be read for its meaning.
    pub waits_for_meaning: std::time::Duration,
    /// The player that was heard last, by its name on the bus.
    pub(super) last_player: RefCell<Option<String>>,
    /// Chats for which the model here had no name.
    pub(super) no_name_for: std::collections::HashSet<i64>,
    /// What was made of their numbers last, for "show me how".
    pub(super) last_worked: Option<super::lookups::LastWorked>,
    /// What of older chats may go where.
    pub(super) old_talk: old_talk::OldTalk,
    /// The chat that may go to the cloud without a question each time.
    pub(super) goes_along_in: Option<Option<i64>>,
    /// When the model here gave no answer although it should have.
    pub(super) failed_here: Option<Instant>,
    /// They just told him to do something, so whoever answers may do it.
    pub(super) may_do: bool,
    /// The chat in which something was read that others wrote.
    pub(super) others_words_in: Option<Option<i64>>,
    /// It was told that this is only a question, and wants to do it all the
    /// same. Then it is put to them.
    pub(super) insists: bool,
    /// New versions of files, until this chat is over.
    pub(super) drafts: Vec<tempfile::TempDir>,
    /// What goes into the file that is about to be made.
    pub(super) to_write_in: Option<String>,
    /// The commands of the answer that is being worked on.
    pub(super) open_job: Option<super::work::Job>,
    /// Pictures that the question at hand is about, when they didn't come with
    /// it.
    pub(super) to_look_at: Vec<PathBuf>,
    /// Pictures that were made small already, for whoever looks again.
    pub(super) small_copies: RefCell<Vec<(PathBuf, String)>>,
    /// Chats were looked through for names that are only buttons.
    pub(super) looked_for_buttons: bool,
    /// The settings as they were when they were last put on the timeline.
    noted: Settings,
    /// What the last answer about their data was about, for "and who can see
    /// it?"
    pub(super) data_subject: Option<my_data::What>,
    /// The same from the answer before this one.
    pub(super) data_before: Option<my_data::What>,
    /// When the updates that run right now were last done before.
    pub(super) cut_short: Option<chrono::DateTime<chrono::Local>>,
    /// The chat that is going on is a private one, and this was before it.
    pub(super) private: Option<super::private_chat::Private>,
    pub(super) canon: CanonResolver,
    pub(super) characters: CharacterRegistry,
    pub(super) search: SemanticSearchService,
    /// A model on its way here.
    pub(super) download: Arc<Download>,
}

impl Assistant {
    pub fn new(settings: Settings, parts: Parts) -> Self {
        let mut brain = Brain::new(&settings, parts.gate.clone());
        let (places, runner) = (parts.models_from.clone(), Arc::clone(&parts.runner));
        // What just failed isn't tried again for every sentence.
        let failed: std::sync::Mutex<Option<(Instant, StillDown)>> = std::sync::Mutex::default();
        brain.waker = Some(Box::new(move |trouble| {
            let mut failed = failed.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((when, why)) = failed.as_ref() {
                if when.elapsed() < Duration::from_secs(60) {
                    return Err(why.clone());
                }
            }
            let woken = super::get_model::wake(&places, runner.as_ref(), trouble);
            *failed = match &woken {
                Err(why @ StillDown::Failed(_)) => Some((Instant::now(), why.clone())),
                _ => None,
            };
            woken
        }));
        let endpoint = parts.models_from.endpoint.clone();
        brain.is_stuck = Some(Box::new(move || super::get_model::is_stuck(&endpoint)));
        let learned = Learned::load(&parts.memory);
        let frustrations = Frustrations::at(parts.memory.path());
        let conversation = parts.memory.get_or_create_active_conversation().ok();
        // Until the desktop is asked, by `look_at_the_clock`.
        said_at::count_to_24(false);
        let mut assistant = Self {
            brain,
            learned,
            speaker: Speaker::default(),
            last_answer: None,
            from_another_chat: false,
            part_of: None,
            last_taught: None,
            on_the_output: None,
            brought_up: RefCell::default(),
            verdict: None,
            counts_to_24: false,
            told_of_the_lock: false,
            told_of_the_settings: std::cell::Cell::new(false),
            own_settings_went_back: false,
            said_no_to_the_cloud: false,
            just_emptied: false,
            kept_request: true,
            by_menu: false,
            was_picked: false,
            by_a_press: false,
            on_a_button: None,
            by_an_ai: false,
            in_the_menu: false,
            pressed: false,
            spoke_already: false,
            voice_test: None,
            has_to_read: false,
            just_removed: None,
            ran: RefCell::default(),
            seen: VecDeque::new(),
            conversation,
            before: None,
            acted: None,
            deeds: Vec::new(),
            because: RefCell::default(),
            told_why: false,
            at_hand: super::at_hand::AtHand::default(),
            brought: Vec::new(),
            with_words: false,
            dropped: None,
            asked_about: std::cell::Cell::new(None),
            opens_in: String::new(),
            asked_for: String::new(),
            did_itself: None,
            opens_elsewhere: false,
            on_its_way: false,
            in_an_order: None,
            read_in_part: false,
            has_read: false,
            reads_for: None,
            signed_in: false,
            late: Vec::new(),
            opens_next: VecDeque::new(),
            last_here: None,
            relabelled: None,
            settled: false,
            last_sum: None,
            was_read: None,
            asked_so_far: 0,
            in_a_shortcut: false,
            no_meaning: None,
            away_since: None,
            told_about_add_ons: std::cell::Cell::new(false),
            asked_for_the_terminal: std::cell::Cell::new(None),
            about_timers: None,
            last_timer: None,
            made: None,
            to_look_up: None,
            offered_to_look_up: None,
            pictures_found: None,
            page_read: None,
            may_look_up: None,
            on_pages: Vec::new(),
            pages_before: Vec::new(),
            about_himself: false,
            looked_in_vain: false,
            told_of_a_year: false,
            told_of_that: false,
            keeps_house: false,
            has_seen_the_house: false,
            said_its_new: std::cell::Cell::new(false),
            says_what_he_reads: std::cell::Cell::new(false),
            needs_a_new_sign_in: std::cell::Cell::new(false),
            to_install: None,
            says_its_back: std::cell::Cell::new(false),
            only_small_talk: std::cell::Cell::new(false),
            a_model_said_it: std::cell::Cell::new(false),
            models_lines: RefCell::default(),
            known: RefCell::default(),
            in_the_hello: std::cell::Cell::new(None),
            took_it_for: None,
            stood_for: None,
            shaky: None,
            went_wrong: None,
            frustrations,
            asked_which_background: None,
            offered: None,
            suggested: suggest::Suggested::default(),
            asked_in_talk: None,
            looked: None,
            came_from: None,
            desktop_talk: None,
            desktop_in_passing: false,
            desktop_names: None,
            cut_off: None,
            scopes: None,
            patience: launch::PATIENCE,
            waits_for_meaning: std::time::Duration::from_secs(3),
            last_player: RefCell::default(),
            no_name_for: Default::default(),
            last_worked: None,
            old_talk: Default::default(),
            goes_along_in: None,
            failed_here: None,
            may_do: false,
            others_words_in: None,
            insists: false,
            drafts: Vec::new(),
            to_write_in: None,
            open_job: None,
            to_look_at: Vec::new(),
            small_copies: RefCell::default(),
            looked_for_buttons: false,
            why_about: None,
            data_subject: None,
            data_before: None,
            noted: settings.clone(),
            cut_short: None,
            private: None,
            settings,
            parts,
            turns: Vec::new(),
            first_words: false,
            canon: CanonResolver::new(),
            characters: CharacterRegistry::new(),
            search: SemanticSearchService::new(),
            download: Arc::default(),
        };
        assistant.load_conversation();
        assistant
    }

    /// Give the assistant its models.
    pub fn with_models(
        mut self,
        local: Option<Arc<dyn crate::core::ai_router::LlmClient>>,
        cloud: Option<Arc<dyn super::gate::CloudModel>>,
    ) -> Self {
        self.brain.local = local;
        self.brain.cloud = cloud;
        self
    }

    /// Write the log that the service writes.
    #[cfg(feature = "testing")]
    pub fn with_a_log(&mut self) {
        self.parts.log = RuntimeLogCapture::new();
    }

    /// Pretend to be on another kind of computer or account.
    #[cfg(feature = "testing")]
    pub fn set_situation(&mut self, situation: impl Fn() -> Situation + Send + 'static) {
        self.parts.situation = Box::new(situation);
    }

    pub fn status(&self) -> Status {
        let set = Status::as_set(&self.settings);
        Status {
            mode: match self.is_private() {
                true => AiMode::Local,
                false => self.brain.mode,
            },
            private: self.is_private(),
            conversation: self.conversation,
            timers: self.parts.timers.all(),
            counts_to_24: self.counts_to_24,
            cloud_voice: set.cloud_voice && !self.is_private(),
            ..set
        }
    }

    /// The same for one window, which can be in a folder of its own.
    pub fn status_in(&self, session: &Session) -> Status {
        let folder = self.cwd(session);
        Status {
            folder: (folder != self.parts.home).then(|| paths::friendly(&folder)),
            ..self.status()
        }
    }

    /// Who is who in a chat: the name Paco was told, and Paco.
    pub(super) fn with_names(&self, chat: &str) -> String {
        let you = self.learned.name().unwrap_or("You");
        chat.lines()
            .map(|line| {
                let said = |role: &str| line.strip_prefix(role);
                if let Some(rest) = said("user: ") {
                    format!("{you}: {rest}")
                } else if let Some(rest) = said("assistant: ") {
                    t!("engine.paco", rest = rest)
                } else {
                    line.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The last things said, oldest first: what the person said, what Paco
    /// answered, and what was shown with it. Out of what is kept, because what
    /// he has in mind of a long chat is only a summary of it.
    pub fn so_far(&self, most: usize) -> Vec<Said> {
        let mut all = match self.is_private() {
            true => self.in_mind(),
            false => self.this_chat(),
        };
        // Stopped before it had an answer.
        all.retain(|said| !said.answer.is_empty() || !said.things.is_empty());
        let mut last = all.split_off(all.len().saturating_sub(most));
        // Of the oldest ones only the end, when there is very much of it.
        let mut room = ROOM_FOR_OUTPUT;
        for said in last.iter_mut().rev() {
            let long = said.things.output.as_ref().map_or(0, String::len);
            if long > room {
                let output = said.things.output.as_deref().unwrap_or_default();
                said.things.output = Some(last_lines(output, SHOWN_LINES));
            }
            room = room.saturating_sub(long);
        }
        bash_or_talk::mark(&mut last, &(self.parts.apps)());
        last
    }

    /// What was said, as he has it in mind.
    pub(super) fn in_mind(&self) -> Vec<Said> {
        let mut all: Vec<Said> = Vec::new();
        for turn in &self.turns {
            let at = Some(turn.at);
            match turn.role {
                "user" => all.push(Said {
                    asked: turn.text.clone(),
                    brought: turn.things.pictures.clone(),
                    at,
                    ..Said::default()
                }),
                "assistant" => match all.last_mut() {
                    Some(said) if said.answer.is_empty() => {
                        said.answer.clone_from(&turn.text);
                        said.cloud.clone_from(&turn.cloud);
                        said.things.clone_from(&turn.things);
                    }
                    _ => all.push(Said {
                        answer: turn.text.clone(),
                        cloud: turn.cloud.clone(),
                        things: turn.things.clone(),
                        at,
                        ..Said::default()
                    }),
                },
                _ => {}
            }
        }
        all
    }

    /// A short hello, and whether there is something in it that has to be
    /// seen. Said once, so only ask for it to show it.
    pub fn hello(&mut self) -> (String, bool) {
        if !self.is_new_here() {
            self.tell_of_the_update();
        }
        self.only_small_talk.set(false);
        let text = self.greeting();
        (text, !self.only_small_talk.get() || self.said_its_new.get())
    }

    /// When nobody will see a hello. What there is to say waits for one that
    /// is seen.
    pub fn hello_in_passing(&self) {
        if self.is_new_here() {
            // Later on, this version is no update for them.
            self.said_hello_with_this_version();
        }
    }

    /// For a window that opens: what is at hand, and at once. The third is
    /// whether there may be more to say, which [`Self::by_the_way`] finds out.
    pub fn hello_at_once(&mut self) -> (String, bool, bool) {
        if !self.is_new_here() {
            self.tell_of_the_update();
        }
        self.only_small_talk.set(false);
        match self.at_hand() {
            Some(text) => {
                let news = !self.only_small_talk.get() || self.said_its_new.get();
                (text, news, false)
            }
            None => (self.small_talk(), self.said_its_new.get(), true),
        }
    }

    /// The looks that [`Self::by_the_way`] needs and that take a while.
    pub fn looks_ahead(&self) -> Ahead {
        let mut commands = vec![super::at_sign_in::list_of_starts(&self.parts.home)];
        commands.extend(self.looks_for_updates());
        Ahead {
            commands,
            runner: self.parts.runner.clone(),
            home: self.parts.home.clone(),
        }
    }

    /// What can only be said after a look around. For the hello, a moment
    /// after it, with what was seen ahead.
    pub fn by_the_way(&self, seen: Seen) -> Option<String> {
        self.known.replace(seen);
        let says = self.looked_for();
        self.known.take();
        says
    }

    /// Picking up where things were left beats any other line, so that is
    /// tried first; then Paco has something to say about the hour.
    pub fn greeting(&self) -> String {
        let says = self.at_hand();
        let says = says.or_else(|| {
            let hey = self.hey();
            self.looked_for().map(|says| [hey, says].concat())
        });
        says.unwrap_or_else(|| self.small_talk())
    }

    fn hey(&self) -> String {
        let name = self.learned.name();
        name.map_or(String::new(), |name| t!("engine.hey", name = name))
    }

    /// A mistake in the settings file, once per start: which line it is, and
    /// what counts instead.
    fn lines_i_cant_read(&self) -> Option<String> {
        let unread = Settings::unread();
        if unread.is_empty() || self.told_of_the_settings.replace(true) {
            return None;
        }
        let lines: Vec<String> = unread
            .iter()
            .map(|one| match one.key.is_empty() {
                true => one.line.to_string(),
                false => format!("{} ({})", one.line, one.key),
            })
            .collect();
        let file = crate::core::paths::friendly(&Settings::path());
        let lines = lines.join(", ");
        Some(match unread.iter().any(|one| one.is_strict_now) {
            true => t!(
                "engine.lines_i_cant_read_strict",
                file = file,
                lines = lines
            ),
            false => t!("engine.lines_i_cant_read", file = file, lines = lines),
        })
    }

    /// What he knows without looking around.
    fn at_hand(&self) -> Option<String> {
        if self.is_new_here() {
            // Nothing is new about it for them.
            self.only_small_talk.set(true);
            self.said_hello_with_this_version();
            let key = spoken_key(&self.settings.desktop.hotkey);
            // Someone new sees one of three, and nothing on it tells of the others.
            let around = match self.has_its_own_desktop() {
                Some(true) => t!("engine.whats_beside_me"),
                _ => "",
            };
            return Some(t!(
                "engine.im_paco_say_what_you_want",
                key = key,
                around = around
            ));
        }
        let hey = |says: String| Some([self.hey(), says].concat());
        if let Some(news) = self.went_back() {
            return hey(news);
        }
        if let Some(news) = self.lines_i_cant_read() {
            return hey(news);
        }
        if let Some(news) = self.trouble_to_tell() {
            return hey(news);
        }
        if let Some(news) = self.folders_from_before() {
            return hey(news);
        }
        // It is in the chat too, so it stays when they go on. One thing at a
        // time is enough.
        if self.said_its_new.get() {
            if let Some(news) = self.the_news() {
                return hey(news);
            }
        }
        // Once. Who says something else has better things to do, and it comes
        // up again when it would help.
        let asked = self.asked_for_the_terminal.get();
        let before = self.settings.terminal.brought_up;
        if self.may_ask_for_the_terminal() && !before && asked != Some(false) {
            self.asked_for_the_terminal.set(Some(true));
            return hey(t!("commands.may_i_see_it").into());
        }
        if let Some(news) = self.took_back() {
            return hey(news);
        }
        if let Some(news) = self.learned.coming_up(chrono::Local::now().date_naive()) {
            return hey(news);
        }
        if let Some(open) = self.what_waits_on_my_list() {
            return hey(open);
        }
        self.something_unfinished().and_then(hey)
    }

    /// What takes a look at the computer first.
    fn looked_for(&self) -> Option<String> {
        // Once is enough: it may be how someone wants it.
        let add_ons = Topic::all(speaking_up::Kind::AddOns);
        if self.add_ons_are_off()
            && self.may_bring_up(&add_ons, true)
            && !self.told_about_add_ons.replace(true)
        {
            self.brought_up.replace(Some(add_ons));
            self.parts
                .journal
                .note("The desktop switched all add-ons off, the TalkOS one too");
            return Some(t!("engine.the_desktop_crashed_and_switched_all").into());
        }
        self.model_could_come_now()
            .map(str::to_string)
            .or_else(|| self.settings_an_update_changed())
            .or_else(|| self.something_starts_now())
            .or_else(|| self.snapshots_that_failed())
            .or_else(|| self.backup_that_failed())
            .or_else(|| self.updates_that_wait())
            .or_else(|| {
                let (offer, says) = self.something_untouched()?;
                self.in_the_hello.set(Some(offer));
                Some(says.to_string())
            })
    }

    fn small_talk(&self) -> String {
        self.only_small_talk.set(true);
        let name = self.learned.name();
        let hey = self.hey();
        let own = Theme::load();
        if let Some(greeting) = own.words.get("greeting") {
            return greeting.clone();
        }
        let temper = self.parts.memory.load_character_settings();
        if temper.is_ok_and(|temper| temper::is_plain(&temper)) {
            return t!("engine.what_do_you_need", hey = hey);
        }
        self.characters
            .get("paco")
            .and_then(|paco| paco.boot_greeting(name))
            .map(|line| voice::without_clock(&line, name))
            .unwrap_or_else(|| t!("engine.what_do_you_need", hey = hey))
    }

    /// Nobody has said anything here yet.
    pub(super) fn is_new_here(&self) -> bool {
        self.turns.is_empty()
            && self.learned.is_empty()
            && self
                .parts
                .memory
                .conversations_with_messages_after(0)
                .is_ok_and(|all| all.is_empty())
    }

    /// The answer to "what should I call you?", which is only asked once.
    pub(super) fn first_name(&self, text: &str) -> Option<String> {
        let said = text.trim().trim_end_matches(['.', '!']);
        let low = said.to_lowercase();
        let start = ["i'm ", "i am ", "it's ", "just "]
            .iter()
            .find(|start| low.starts_with(**start))
            .map_or(0, |start| start.len());
        let name = said.get(start..)?.trim();
        let plain = name.chars().count() <= 24
            && (1..=2).contains(&name.split_whitespace().count())
            && name
                .chars()
                .all(|c| c.is_alphabetic() || c == ' ' || c == '-' || c == '\'');
        let other = [
            "test",
            "testing",
            "nothing",
            "none",
            "skip",
            "later",
            "maybe",
            "why",
            "what",
            "who",
            "ok",
            "okay",
            "cool",
            "nice",
            "here",
            "ready",
            "fine",
            "good",
            "lost",
            "new here",
            "calculator",
            "browser",
            "internet",
            "firefox",
            "chrome",
            "spotify",
            "youtube",
            "google",
            "word",
            "excel",
            "email",
            "mail",
            "music",
            "photos",
            "pictures",
            "camera",
            "calendar",
            "clock",
            "notes",
            "weather",
            "games",
            "terminal",
            "settings",
            "files",
        ];
        let means_more = understand(name).is_some()
            || private_chat::understand(name).is_some()
            || everyday::understand(name).is_some()
            || other.contains(&name.to_lowercase().as_str())
            || names::folder_named(name).is_some()
            // A phrase that stands for an order already.
            || self.learned.wants_word_for_word(said).is_some()
            // "End day" is an order, and "Mary Jane" isn't one.
            // "It's too dark" is no name either.
            || ((start == 0 || name == name.to_lowercase())
                && slips::any_everyday_word(name))
            || apps::kind_of(name).is_some()
            || crate::core::desktop::gnome::settings_page(&name.to_lowercase()).is_some()
            || (self.parts.apps)().iter().any(|app| {
                // Only an exact word: a name may well look like an app's.
                name.split(' ').any(|n| app.name.eq_ignore_ascii_case(n))
                    || app
                        .name
                        .split_whitespace()
                        .any(|word| word.eq_ignore_ascii_case(name))
            });
        (plain && !means_more).then(|| {
            // "sam" is Sam, "McKay" stays as typed.
            name.split_whitespace()
                .map(|part| {
                    let mut letters = part.chars();
                    letters.next().map_or(String::new(), |first| {
                        first.to_uppercase().collect::<String>() + letters.as_str()
                    })
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    /// A few things worth saying now, for someone who doesn't know what to say.
    pub fn suggestions(&self) -> Vec<String> {
        if self.asked_for_the_terminal.get() == Some(true) && !self.is_new_here() {
            return [
                t!("engine.you_can_always_see_my_terminal"),
                t!("engine.see_my_terminal_just_this_time"),
                t!("engine.never_look_at_my_terminal"),
            ]
            .map(str::to_string)
            .to_vec();
        }
        if let Some(name) = self.starts_since_lately() {
            return vec![
                t!("speaking_up.let_it").to_string(),
                t!("speaking_up.stop_it", name = name),
                t!("at_sign_in.what_starts").to_string(),
            ];
        }
        if self.says_what_he_reads.get() {
            let mut answers = vec![t!("read_in.keep_it_so").to_string()];
            let folders = &self.settings.files.indexed_folders;
            answers.extend(folders.iter().take(3).map(|f| format!("stop reading {f}")));
            return answers;
        }
        if let Some(offer) = self.in_the_hello.get() {
            return offer.answers().map(str::to_string).to_vec();
        }
        // What the news is about, one press away.
        if self.said_its_new.get() && self.has_its_own_desktop() == Some(false) {
            return vec![
                own_desktop::TAKE.to_string(),
                t!("news.whats_new").to_string(),
                t!("engine.what_can_you_do").to_string(),
            ];
        }
        let failed = self
            .parts
            .journal
            .last()
            .is_some_and(|record| record.failed());
        let first = if self.says_its_back.get() {
            t!("snapshots.undo_going_back")
        } else if self.said_its_new.get() {
            t!("news.whats_new")
        } else if failed {
            t!("engine.what_went_wrong")
        } else if self.add_ons_are_off() {
            "fix the windows key"
        } else if self.is_new_here() {
            "open files"
        } else {
            t!("engine.whats_taking_up_space")
        };
        let third = if self.learned.is_empty() {
            t!("engine.what_do_you_store")
        } else {
            t!("engine.what_do_you_know_about_me")
        };
        [first, t!("engine.what_can_you_do"), third]
            .map(str::to_string)
            .to_vec()
    }

    /// Answer what someone said.
    pub fn handle(&mut self, session: &mut Session, text: &str, progress: OnProgress) -> Reply {
        let lasts = self.settings.commands.password_lasts;
        session.heard = text.trim().to_string();
        let mut open = std::mem::take(&mut session.open);
        // Another chat may begin in here, in the same window.
        let (is_a_window, from_elsewhere) = (session.is_a_window, session.is_from_elsewhere);
        let seconds = lasts.seconds().filter(|_| is_a_window);
        let (was, since) = (self.settings.clone(), chrono::Local::now());
        let (mut reply, opened) = open.through(seconds, || self.handle_it(session, text, progress));
        self.own_settings_can_go_back(&was, since, text);
        session.open = open;
        session.is_a_window = is_a_window;
        session.is_from_elsewhere = from_elsewhere;
        session.heard.clear();
        session.said_yes_to.clear();
        if opened {
            one_password::is_enough(lasts, &mut reply);
        }
        reply
    }

    /// A setting of TalkOS itself goes on the list of what can be undone, like
    /// one of the desktop. Else "undo that" would mean what came before it.
    fn own_settings_can_go_back(
        &mut self,
        was: &Settings,
        since: chrono::DateTime<chrono::Local>,
        asked: &str,
    ) {
        let undid = std::mem::take(&mut self.own_settings_went_back);
        // Where the file is gone, they had their settings deleted.
        if undid || *was == self.settings || !Settings::path().exists() {
            return;
        }
        let Some(back) = settings_file::what_was(was, &self.settings) else {
            return;
        };
        // Something that was written down in this turn brings its own way back.
        let has_one = |change: &Change| change.when >= since;
        if self.parts.undo.all().last().is_some_and(has_one) {
            return;
        }
        let about = t!("engine.my_setting").to_string();
        // A press in the menu is no line of the chat, so it is said here.
        self.stood_for = Some(asked.to_string());
        let kept = self.write_down(about, Vec::new(), vec![[OWN, &back].concat()]);
        self.stood_for = None;
        if let Err((why, _)) = kept {
            self.log("WARN", &format!("no way back for a setting: {why}"));
        }
    }

    fn own_settings_back(&mut self, back: &str) {
        self.own_settings_went_back = true;
        let then = match settings_file::as_it_was(&self.settings, back) {
            Ok(then) => then,
            Err(e) => return self.log("WARN", &format!("a setting stays: {e}")),
        };
        if let Err(e) = then.save() {
            return self.log("WARN", &format!("a setting stays: {e}"));
        }
        self.settings = then;
        self.has_to_read = true;
        self.thinks_by_the_settings();
    }

    fn handle_it(&mut self, session: &mut Session, text: &str, progress: OnProgress) -> Reply {
        let started = Instant::now();
        let text = text.trim();
        // Emptied from another terminal since then.
        self.start_over_with(session, &boxes::that_went());
        let was_private = self.is_private();
        // A key in the chat stays out of the chat.
        if let Some(key) = keys::in_text(text) {
            return self.handle_secret(session, &key, progress);
        }
        if text.is_empty() {
            return Reply::say(self.greeting());
        }
        // Not even that a private chat began.
        if private_chat::understand(text) != Some(private_chat::Wish::Start) {
            self.log(
                "INFO",
                &format!("input_received cmd=\"{}\"", text.replace('"', "'")),
            );
        }
        self_test::someone_asks();
        self.note_own_changes();
        if self.has_to_read && !self.by_menu {
            if let Err(e) = self.update_files() {
                self.log("WARN", &format!("file index update failed: {e}"));
            }
        }
        self.someone_is_here();
        self.asked_so_far += 1;
        self.was_read = None;
        self.brain.said_yes = self
            .goes_along_in
            .is_some_and(|chat| chat == self.conversation);
        self.parts.journal.chat = self.conversation;
        self.see_if_it_went_wrong(text);
        let accepted = self.what_it_meant(text);
        self.speaker.hush();
        if let Some(private) = &mut self.private {
            private.may_write &= session.pending.is_some();
        }
        self.first_words = self.is_new_here();
        self.why_about = why::about(text);
        self.data_before = self.data_subject.take();
        // What is only about the window or the list of chats isn't talk.
        let about_a_chat = matches!(session.pending, Some(Pending::DeleteChats(_)))
            && (confirmation(text).is_some() || pick(text, &session.choices).is_some());
        let read = bash_or_talk::read_here(text, &(self.parts.apps)());
        let is_bash = read != Read::Talk;
        self.kept_request = !about_a_chat && !self.by_menu && (is_bash || !is_housekeeping(text));
        let took = which_button(text, &session.choices).map(|one| one.label.clone());
        if let Some(label) = &took {
            self.they_took(label);
        }
        let left_out = !self.kept_request && !self.by_menu;
        let this_chat = self.conversation;
        if self.kept_request {
            self.remember("user", text, false);
        }
        runner::begin();

        if !matches!(understand(text), Some(Intent::WhatYouRan)) {
            self.ran.borrow_mut().clear();
        }
        // A yes, a number or a correction is about what was asked before it.
        let corrects = self.corrects(text);
        let of_its_own = self.kept_request
            && confirmation(text).is_none()
            && pick(text, &session.choices).is_none()
            && !corrects;
        // One of several that could go: its button is an order of its own, and
        // no yes to all of them.
        if matches!(session.pending, Some(Pending::ForgetThese(_))) {
            let one = pick(text, &session.choices).unwrap_or_else(|| text.to_string());
            if session.choices.iter().any(|c| c.say == one) && confirmation(&one).is_none() {
                session.pending = None;
            }
        }
        let was_asked = session.pending.is_some() || session.asked_to_pick;
        let theirs = match pick(text, &session.choices).filter(|_| !was_asked) {
            Some(offer) => offer,
            None => text.to_string(),
        };
        self.asked_for.clone_from(&theirs);
        self.did_itself = Some(theirs.trim().to_string());
        let offered = session.choices.iter().any(|c| c.say == text);
        let in_exact_words = std::mem::take(&mut session.in_exact_words);
        let by_a_press = session.choices.iter().any(|c| c.say == theirs) && !in_exact_words;
        self.on_a_button = (self.was_picked || by_a_press).then(|| theirs.trim().to_string());
        let a_button = self.by_menu || self.by_a_press || offered;
        self.pressed = a_button && session.pending.is_none() && is_known_exactly(text);
        // What is written on a button of mine needs no reading, and neither
        // does what they just said yes to.
        self.settled = accepted.is_some() || a_button && session.pending.is_none();
        let changes = self.open_changes();
        self.made = None;
        self.stood_for = None;
        self.may_look_up = self.to_look_up.take();
        if self.may_look_up.is_some() {
            self.offered_to_look_up.clone_from(&self.may_look_up);
        }
        self.cut_off = None;
        self.brain.answered = None;
        // What a model read in the background belongs to no answer.
        self.brain.take_rounds();
        // What went wrong in the background has nothing to do with this one.
        *self
            .brain
            .still_down
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        *self.brain.beyond.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.read_in_part = false;
        self.has_read = false;
        let chat = self.conversation;
        let reply = self.answer(session, text, progress);
        let reply = match self.to_install.take() {
            Some(path) => self.install_this(session, &path, progress),
            None => reply,
        };
        if self.conversation != chat {
            session.cwd = session.start.clone();
            self.drafts.clear();
        }
        let reply = self.offer_the_model(session, text, reply);
        let reply = self.with_a_way_out(reply);
        let reply = match self.by_menu {
            true => reply,
            false => self.with_ways_to_save(reply),
        };
        if self.has_read {
            self.reads_for = Some(text.to_string());
        }
        let mut reply = self.with_something_to_see(text, reply);
        if let Some((said, meant)) = accepted.filter(|_| reply.ok && !reply.missed) {
            if !asking::leans_on_the_last(&said) {
                self.pick_up(&said, &meant, How::Yes);
            }
        }
        // Also where a model only worked out what was meant: that is what the
        // time went to.
        if reply.source == Source::BuiltIn {
            reply.source = self.brain.answered.take().unwrap_or_default();
        }
        let whole = self.stood_for.take().unwrap_or_else(|| text.to_string());
        let now = self.open_changes();
        if now < changes {
            self.it_was_taken_back(text);
            if let Some(acted) = &mut self.acted {
                acted.undone = true;
            }
        } else if now > changes
            || reply.ok
                && !reply.asks
                && (reply.step_aside
                    || !self.ran.borrow().is_empty()
                    || !self.settings.changed_since(&self.noted).is_empty())
        {
            self.acted = Some(Acted {
                text: whole.clone(),
                undone: false,
                when: Some(Instant::now()),
            });
        }
        if of_its_own {
            self.before = Some(Before {
                text: whole.clone(),
                changed: now > changes,
                made: None,
            });
        } else if let Some(before) = self.before.as_mut().filter(|_| !corrects) {
            // The answer to a question finished it, or it was taken back.
            before.changed = (before.changed || now > changes) && now >= changes;
        }
        if let Some((made, before)) = self.made.take().zip(self.before.as_mut()) {
            before.made = Some(made);
        }
        if !matches!(understand(text), Some(Intent::WhatYouRan)) {
            reply = self.show_or_hide_commands(session, reply);
        }
        let stopped = runner::carry_on();
        if stopped {
            session.pending = None;
            reply = Reply {
                details: reply.details,
                ..Reply::say(self.cut_off.take().unwrap_or(t!("engine.stopped").into()))
            };
        }
        for file in keep::set_aside() {
            let what = stores::what_is_in(&file);
            let file = paths::friendly(&file);
            let told = t!("engine.set_aside", what = what, file = file);
            reply.text = format!("{}\n\n{told}", reply.text);
        }
        if reply.took_ms == 0 {
            reply.took_ms = started.elapsed().as_millis() as u64;
        }
        // Whoever chose the cloud sees who it was here, and why.
        if matches!(reply.source, Source::Local(_)) && self.brain.stays_out_of_this_chat() {
            let why = t!("goes_along.here_as_its_private").to_string();
            reply.credit.get_or_insert(why);
        }
        session.choices = reply.choices.clone();
        const BUTTONS_OF: usize = 6;
        session.buttons.push_back(match reply.asks {
            true => Vec::new(),
            false => reply.choices.clone(),
        });
        if session.buttons.len() > BUTTONS_OF {
            session.buttons.pop_front();
        }
        session.question = match reply.asks {
            true => reply.text.clone(),
            false => String::new(),
        };
        session.asked_to_pick =
            !reply.choices.is_empty() && (reply.asks || reply.text.trim_end().ends_with('?'));
        // What was just deleted isn't written down again.
        let went = boxes::that_went();
        if !went.is_empty() {
            self.start_over_with(session, &went);
            if went.contains(&boxes::Kind::Chats) {
                // Nor does it stay in the window.
                reply.talk = Some(Vec::new());
            }
            return reply;
        }
        self.note_own_changes();
        self.note_what_is_shown(&reply);

        // A yes or a number belongs to what was asked before it.
        let before = self.deeds.last().filter(|_| was_asked && !of_its_own);
        let of = before.map_or(theirs, |deed| deed.asked.clone());
        if of_its_own {
            self.keep_for_the_next_line(text, &whole, &reply);
        }
        if stopped {
            self.it_was_stopped();
        }
        self.note_the_deed(session, &of, &reply);
        // It is right there, and nobody needs to hear it as well.
        let plain = !reply.asks && reply.choices.is_empty() && !reply.text.contains('\n');
        if reply.ok && reply.step_aside && plain {
            reply.aloud.get_or_insert_default();
        }
        reply.to_bash = matches!(read, Read::Bash { .. });
        reply.took = took;
        if let Some(talk) = &mut reply.talk {
            bash_or_talk::mark(talk, &(self.parts.apps)());
        }
        self.in_few_words(&mut reply);
        self.speak(&mut reply);
        let another_chat = std::mem::take(&mut self.from_another_chat);
        let there = std::mem::take(&mut self.old_talk.written_there);
        let private = match self.this_chat_goes_along() {
            // What he knows about them isn't part of that, nor an older chat.
            // What was written over there is known there.
            true => {
                let theirs = reply.about_them || self.learned.is_said_in(&reply.text);
                !there && (another_chat || theirs)
            }
            false => reply.details.is_some() || !reply.evidence.is_empty(),
        };
        // They said no to the cloud for this one, and that no doesn't end with
        // the next question.
        let private = std::mem::take(&mut self.said_no_to_the_cloud) || private;
        // What the AI answered it goes on from, also when that was a list of
        // chats. "Delete that one?" has its name in it, and is about to go.
        let goes_on = reply.source != Source::BuiltIn && !reply.asks;
        if left_out && goes_on && self.conversation == this_chat {
            self.remember("user", text, false);
            self.kept_request = true;
        }
        if self.kept_request {
            let by_our_code = reply.source == Source::BuiltIn && !reply.to_bash && !was_asked;
            if let Some(order) = self.did_itself.take().filter(|_| by_our_code) {
                reply.used = self.done_by_our_code(&order, &reply);
            }
            self.keep_what_he_read(&mut reply);
            let message = self.remember("assistant", &reply.with_its_credit(), private);
            if let Source::Cloud(model) = &reply.source {
                self.it_was_the_cloud(message, model);
            }
            self.it_showed(message, &reply);
        }
        if reply.copy.is_none() {
            self.last_answer = Some((reply.text.clone(), reply.details.clone()));
        }
        let level = if reply.ok { "INFO" } else { "WARN" };
        let just_emptied = std::mem::take(&mut self.just_emptied);
        if was_private {
            return reply;
        }
        self.log(
            level,
            &format!(
                "reply source=\"{}\" ok={} took_ms={} text=\"{}\"",
                reply.source.label(),
                reply.ok,
                reply.took_ms,
                // Right after something was deleted, its name has no place here.
                match just_emptied {
                    true => String::new(),
                    false => shorten(&reply.text.replace(['"', '\n'], " "), 160),
                }
            ),
        );
        reply
    }

    /// The one last place before an answer is shown. Marks, an empty box of
    /// code or nothing at all is no answer, wherever it came from.
    fn with_something_to_see(&self, text: &str, reply: Reply) -> Reply {
        let other = reply.details.is_some()
            || reply.talk.is_some()
            || reply.secret.is_some()
            || reply.menu.is_some()
            || reply.copy.is_some()
            || !reply.chats.is_empty();
        if other || has_something_to_see(&reply.text) || runner::stopping() {
            return reply;
        }
        self.log("ERROR", &format!("an empty answer: {:?}", reply.text));
        if !reply.choices.is_empty() {
            return Reply {
                text: t!("engine.did_you_mean_one_of_these").into(),
                by_key: true,
                ..reply
            };
        }
        self.not_done(text)
    }

    /// Nothing came of it, as far as what ran in this turn says so too.
    fn not_done(&self, order: &str) -> Reply {
        let ran: Vec<String> = self.ran.borrow().clone();
        match ran.iter().any(|command| changes_something(command)) {
            true => Reply::sorry(t!("engine.i_did_something_not_sure")).details(ran.join("\n")),
            false => not_done(order),
        }
    }

    /// The same line once more, as if it was typed again, with everything that
    /// is asked first. It runs where it ran before when it needs that folder.
    pub fn run_again(&mut self, session: &mut Session, text: &str, progress: OnProgress) -> Reply {
        let here = self.cwd(session);
        let mut there = self.commands_that_ran().into_iter().rev();
        let there = there
            .find(|record| record.command.trim() == text.trim())
            .map(|record| PathBuf::from(record.cwd))
            .filter(|there| *there != here && there.is_dir() && needs_its_folder(text, there));
        let Some(there) = there else {
            return self.handle(session, text, progress);
        };
        session.cwd = Some(there.clone());
        let mut reply = self.handle(session, text, progress);
        if session.cwd.as_ref() == Some(&there) && session.pending.is_none() {
            session.cwd = Some(here);
        }
        let folder = paths::friendly(&there);
        reply.text = t!("engine.where_it_ran", folder = folder, says = reply.text);
        reply
    }

    /// Put on the timeline what TalkOS changed about itself since the last
    /// time, by asking or by hand in the file.
    pub(super) fn note_own_changes(&mut self) {
        let now = self.settings.changed_since(&self.noted);
        if !self.is_private() {
            for change in now {
                self.parts.journal.note(&change);
            }
        }
        self.noted = self.settings.clone();
    }

    /// A new version is on the timeline too: what stops working after it may
    /// be its fault.
    pub fn note_the_version(&self) {
        let version = ["version ", crate::core::this_version()].concat();
        let before = self.parts.journal.last_note("version ");
        if before.as_deref() != Some(version.as_str()) {
            self.parts.journal.note(&version);
        }
    }

    pub(super) fn open_changes(&self) -> usize {
        let all = self.parts.undo.all();
        all.iter().filter(|change| !change.undone).count()
    }

    /// The answer to what was typed into a hidden box. What that was goes
    /// nowhere: not into the chat, not into a log.
    pub fn handle_secret(
        &mut self,
        session: &mut Session,
        secret: &Secret,
        progress: OnProgress,
    ) -> Reply {
        self.speaker.hush();
        self.log("INFO", "a key was typed into the hidden box");
        self.remember("user", "(a key, typed into the hidden box)", true);
        let started = Instant::now();
        let mut reply = self.take_secret(session, secret, progress);
        reply.took_ms = started.elapsed().as_millis() as u64;
        session.choices = reply.choices.clone();
        session.question = match reply.asks {
            true => reply.text.clone(),
            false => String::new(),
        };
        self.speak(&mut reply);
        self.remember("assistant", &reply.text, false);
        reply
    }

    /// Say the answer out loud, when that is on. The cloud voice gets only
    /// what the user lets it have.
    fn speak(&mut self, reply: &mut Reply) {
        if let Some(trouble) = self.speaker.trouble() {
            reply.text = t!(
                "engine.my_cloud_voice_didnt_work_i",
                text = reply.text,
                trouble = trouble
            );
        }
        let test = self
            .voice_test
            .take_if(|test| !std::mem::replace(&mut test.said, true));
        if let Some(test) = test {
            let words = t!("cloud_voice.test", n = test.nth);
            self.voice_test = Some(test);
            let (voice, gate) = (&self.settings.voice, &self.parts.gate);
            let said = self.speaker.test(self.cloud_voice(), gate, &words, voice);
            if let Err(e) = said {
                self.log("WARN", &format!("could not speak: {e}"));
            }
            return;
        }
        // The menu shows what a press did, and nobody has to hear it as well.
        let shown = std::mem::take(&mut self.spoke_already) || self.by_menu;
        if shown || !self.settings.voice.speak {
            return;
        }
        let voice = &self.settings.voice;
        let words = speech::out_loud(reply);
        if words.is_empty() {
            return;
        }
        let own = !reply.anyones || !reply.evidence.is_empty() || reply.details.is_some();
        let cloud = (!own || voice.cloud_says_everything)
            .then(|| self.cloud_voice())
            .flatten();
        let said = match cloud {
            Some(cloud) => self
                .speaker
                .say_with(cloud, &self.parts.gate, &words, voice, None),
            None => self.speaker.say(&words, voice),
        };
        if let Err(e) = said {
            self.log("WARN", &format!("could not speak: {e}"));
        }
    }

    /// What I know by heart comes first. When that finds nothing, it isn't
    /// the end: a model may understand what was meant, and can look further.
    pub(super) fn calculate(&mut self, expression: &str) -> Reply {
        match meval::eval_str(expression) {
            Ok(value) if value.is_finite() => {
                self.last_sum = Some((value, 0));
                let written = Marks::here().write(value);
                Reply::say(match crate::core::calc::fraction::of(expression) {
                    Some(fraction) => t!("engine.a_fraction", fraction = fraction, value = written),
                    None => written,
                })
            }
            Ok(_) => Reply::sorry(t!("engine.that_has_no_answer_something_is")),
            Err(_) => Reply::sorry(t!("engine.i_couldnt_make_sense_of_that")),
        }
    }

    /// What a button of mine says. Those are words of mine, and nobody has to
    /// read them.
    fn press(&mut self, session: &mut Session, say: &str, progress: OnProgress) -> Reply {
        self.settled = true;
        let reply = self.answer(session, say, progress);
        self.settled = false;
        reply
    }

    pub(super) fn answer(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        if let Some(reply) = self.what_the_button_opens(session, text) {
            return reply;
        }
        if let Some(reply) = self.by_shortcut(session, text, progress) {
            return reply;
        }
        // He isn't told of it, so no AI could make anything of it.
        if let Some(reply) = self.about_the_self_test(session, text) {
            return reply;
        }
        if let Some(yes) = old_talk::may_it_go(text) {
            return self.old_talk_may_go(session, yes, progress);
        }
        if let Some(asked) = goes_along::for_this_chat(session, text) {
            self.goes_along_in = Some(self.conversation);
            return self.after_going_along(session, &asked, true, progress);
        }
        if let Some(reply) = self.in_words_of_theirs(session, text, progress) {
            return reply;
        }
        let bare_yes = !self.has_tools() && confirmation(text).is_some();
        if !bare_yes && self.is_for_the_ai(session, text) {
            return match self.has_tools() {
                true => self.straight_to_the_ai(session, text, progress),
                false => self.without_an_ai(session, text, progress),
            };
        }
        if let Some((_, ago)) = &mut self.last_taught {
            *ago += 1;
        }
        let answers_a_question = session.pending.is_some();
        let later = std::mem::take(&mut session.later);
        session.put_right = false;
        session.looked_for = false;
        // Before anything looks at the words.
        match bash_or_talk::read_here(text, &(self.parts.apps)()) {
            Read::Bash { script, certain } if certain || !answers_a_question => {
                session.pending = None;
                return self.bash(session, &script, progress);
            }
            Read::Talk
                if !answers_a_question
                    && confirmation(text).is_none()
                    && bash_or_talk::is_one_word(text)
                    && bash_or_talk::runs_alone(text) =>
            {
                // There is a program called `sam`, and people are called Sam.
                let is_me = self.first_words && self.first_name(text).is_some();
                if !is_me && !self.knows(text) && !self.is_an_app(text) {
                    return self.bash(session, text, progress);
                }
            }
            _ => {}
        }
        if let Some(reply) = self.answered(session, text, progress) {
            return match later.is_empty() {
                true => reply,
                false => self.the_rest(session, later, text, reply, progress),
            };
        }
        // Something else said instead of an answer drops the rest.
        if answers_a_question {
            session.pending = None;
            return self.answer(session, text, progress);
        }
        // "Swap desktop 1 and desktop 2" is one thing.
        let is_one = self.on_a_button.as_deref() == Some(text.trim());
        if !is_one && !self.is_about_desktops(text) {
            if let Some(asks) = asks::split(text, &(self.parts.apps)()) {
                return self.one_by_one(session, asks, progress);
            }
        }
        self.do_the_order(session, text, progress)
    }

    /// The very words that they taught him, or that led there before.
    fn in_words_of_theirs(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if self.is_of_his_own() || session.pending.is_some() {
            return None;
        }
        let way = self.their_words_for(text)?;
        self.did_itself = Some(way.clone());
        let reply = self.as_settled(session, &way, progress);
        if !self.is_private() {
            self.learned.was_used(text);
        }
        Some(reply)
    }

    fn is_an_app(&self, name: &str) -> bool {
        matches!(apps::find(&(self.parts.apps)(), name), Found::One(_))
    }

    /// The answer to whatever is open: a question, an offer of the greeting or
    /// the number of a button. `None` when they say something else.
    fn answered(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let asked_in_the_greeting = self.asked_for_the_terminal.get() == Some(true);
        if asked_in_the_greeting {
            self.asked_for_the_terminal.set(Some(false));
            self.settings.terminal.brought_up = true;
            if let Err(e) = self.settings.save() {
                self.log("WARN", &format!("the settings stay as they were: {e}"));
            }
        }
        // "Later" is about the download, and nothing for the list.
        if let Some(Pending::FirstModel(needs)) = &session.pending {
            let needs = needs.clone();
            let picked = pick(text, &session.choices);
            let said = picked.as_deref().unwrap_or(text);
            session.pending = None;
            if let Some(reply) = self.first_model(session, needs, said) {
                return Some(reply);
            }
        }
        self.has_seen_the_news();
        self.says_what_he_reads.set(false);
        self.says_its_back.set(false);
        // A question that came after the greeting is the one that they answer.
        let of_the_hello = self.in_the_hello.take();
        if let Some(offer) = of_the_hello.filter(|_| session.pending.is_none()) {
            match offer.answered(text) {
                Some(whole) if offer.is_left_alone(whole) => {
                    return Some(Reply::say(t!("engine.okay")));
                }
                Some(whole) if offer == super::untouched::Offer::Care => {
                    let every_day = whole == offer.answers()[0];
                    let how = match every_day {
                        true => Housekeeping::EveryDay,
                        false => Housekeeping::AskFirst,
                    };
                    let wish = housekeeping::Wish::Set(Which::All, how);
                    return Some(self.housekeeping(session, wish, progress));
                }
                Some(whole)
                    if offer == super::untouched::Offer::LessMemory
                        && whole == offer.answers()[0] =>
                {
                    return Some(self.keep_less_in_memory(session, progress));
                }
                Some(whole) if offer == super::untouched::Offer::Tidy => {
                    let how = match whole == offer.answers()[0] {
                        true => Housekeeping::EveryDay,
                        false => Housekeeping::Off,
                    };
                    let wish = housekeeping::Wish::Set(
                        Which::These(vec![update_rows::Part::CleanUp]),
                        how,
                    );
                    return Some(self.housekeeping(session, wish, progress));
                }
                Some(whole) => return Some(self.as_settled(session, whole, progress)),
                None => {}
            }
        }
        if let Some(reply) = self.about_my_list(session, text, progress) {
            return Some(reply);
        }
        if session.pending.is_some() {
            if let Some(reply) = self.answer_later(text) {
                session.pending = None;
                return Some(reply);
            }
        }
        if let Some(pending) = session.pending.take() {
            // The number of a button is that button.
            let picked = session
                .choices
                .first()
                .is_some_and(|c| c.say == "yes" || matches!(pending, Pending::Size))
                .then(|| pick(text, &session.choices))
                .flatten();
            let text = picked.as_deref().unwrap_or(text);
            // A no is read before anything else, wherever it stands in it.
            let answer = match self.what_was_answered(session, &pending, text) {
                Answer::Clear(answer) => Some(answer),
                Answer::AskAgain => return Some(ask_again(session, pending)),
                Answer::Off => return Some(Reply::say(voice::left_alone())),
                Answer::Else => None,
            };
            match answer {
                None if matches!(pending, Pending::Setup(_)) => {
                    if let Pending::Setup(name) = pending {
                        return Some(self.setup(
                            session,
                            &name,
                            Wish::Is(setups::split_list(text)),
                        ));
                    }
                }
                None if matches!(pending, Pending::DesktopName(_)) => {
                    if let Pending::DesktopName(number) = pending {
                        return Some(self.name_desktop_as_said(number, text));
                    }
                }
                None if matches!(pending, Pending::Shortcut(_)) => {
                    if let Pending::Shortcut(words) = pending {
                        return Some(self.make_a_shortcut(&words, text.trim()));
                    }
                }
                None if matches!(pending, Pending::When(_)) => {
                    let said = pick(text, &session.choices).unwrap_or_else(|| text.to_string());
                    if let Pending::When(draft) = pending {
                        if let Some(reply) = self.answer_when(session, draft, &said) {
                            return Some(reply);
                        }
                    }
                }
                None if matches!(pending, Pending::Look(_))
                    && pick(text, &session.choices).as_deref().unwrap_or(text)
                        == "just this once" =>
                {
                    if let Pending::Look(ask) = pending {
                        return Some(self.look_once(session, &ask, progress));
                    }
                }
                _ if matches!(pending, Pending::DeleteChats(_))
                    && text == "yes, and don't ask again" =>
                {
                    if let Pending::DeleteChats(doomed) = pending {
                        self.settings.chats.delete_without_asking = true;
                        if let Err(e) = self.settings.save() {
                            self.log("WARN", &format!("setting not kept: {e}"));
                        }
                        let mut reply = self.delete_chats(&doomed, false);
                        reply.text.push_str(t!("engine.from_now_on_one_chat_goes"));
                        return Some(reply);
                    }
                }
                _ if matches!(pending, Pending::DeleteChats(_)) && text == "yes, everything" => {
                    if let Pending::DeleteChats(doomed) = pending {
                        return Some(self.delete_chats(&doomed, true));
                    }
                }
                None if matches!(pending, Pending::Town(_))
                    && !is_a_way_out(text)
                    && !is_another_request(text)
                    && understand(text).is_none()
                    && text.split_whitespace().count() <= 5 =>
                {
                    if let Pending::Town(ask) = pending {
                        return Some(self.town(session, text, ask));
                    }
                }
                None if matches!(pending, Pending::WhichNumber(..))
                    && episodes::number_in(text).is_some() =>
                {
                    let number = episodes::number_in(text);
                    if let (Pending::WhichNumber(group, play), Some(number)) = (pending, number) {
                        return Some(self.it_is_number(session, &group, *play, number, progress));
                    }
                }
                // The next thing said is the name, or the place.
                None if matches!(pending, Pending::Name(_) | Pending::Tree(_))
                    && !is_a_way_out(text)
                    && !is_another_request(text)
                    && text.split_whitespace().count() <= 8 =>
                {
                    let said = pick(text, &session.choices).unwrap_or_else(|| text.to_string());
                    return Some(self.make(session, answered(pending, &said)));
                }
                None if matches!(pending, Pending::Blank(_))
                    && !is_a_way_out(text)
                    && text.split_whitespace().count() <= 8 =>
                {
                    let said = pick(text, &session.choices).unwrap_or_else(|| text.to_string());
                    if let Pending::Blank(start) = pending {
                        let whole = format!("{start}{said}");
                        return Some(self.as_settled(session, &whole, progress));
                    }
                }
                _ if matches!(pending, Pending::Size)
                    && resolution::keeps_the_size(text).is_some() =>
                {
                    let keep = resolution::keeps_the_size(text).unwrap_or_default();
                    return Some(self.keep_the_size(keep));
                }
                _ if matches!(pending, Pending::SeeTerminal) => {
                    let picked = pick(text, &session.choices);
                    let text = picked.as_deref().unwrap_or(text);
                    if let Some(see) = commands::answer(text) {
                        return Some(self.see_the_terminal(see));
                    }
                }
                // A bare yes to "the trash, or for good?" is the one that can
                // be taken back.
                _ if matches!(pending, Pending::Remove(..)) => {
                    let picked = pick(text, &session.choices);
                    let said = picked.as_deref().unwrap_or(text);
                    let which = yes_or_no::trash_or_gone(said, &session.question);
                    let Pending::Remove(removes, trashes) = pending else {
                        return Some(Reply::say(voice::left_alone()));
                    };
                    match which {
                        yes_or_no::Which::Gone => {
                            let mut removes = removes;
                            removes.for_good = true;
                            return Some(self.run_plan(session, &removes, progress));
                        }
                        yes_or_no::Which::Trash => {
                            return Some(self.run_plan(session, &trashes, progress))
                        }
                        yes_or_no::Which::Neither => {
                            return Some(Reply::say(t!("engine.okay_nothing_is_deleted")))
                        }
                        yes_or_no::Which::Unclear => {
                            return Some(ask_again(session, Pending::Remove(removes, trashes)))
                        }
                        yes_or_no::Which::Other => {}
                    }
                }
                Some(answer) => return Some(self.settle(session, pending, answer, progress)),
                // "Back up before every update" is no other wish. It joins the
                // update that waits for a yes, and nothing is asked twice.
                None if matches!(&pending, Pending::Plan(plan) if snapshots::is_an_update(plan)) => {
                    let picked = pick(text, &session.choices);
                    let said = picked.as_deref().unwrap_or(text);
                    let Pending::Plan(plan) = pending else {
                        return Some(Reply::say(voice::left_alone()));
                    };
                    if snapshots::understand(said) == Some(snapshots::Wish::BeforeUpdates(true)) {
                        return Some(self.on_and_then_update(session, plan, progress));
                    }
                }
                // While the box is open, someone may ask where keys come from.
                None if matches!(pending, Pending::Key(_)) => {
                    session.pending = Some(pending);
                    let picked = pick(text, &session.choices);
                    let text = picked.as_deref().unwrap_or(text);
                    match understand(text) {
                        Some(Intent::Key(wish)) => return Some(self.about_key(session, wish)),
                        Some(Intent::SearchKey(wish)) => {
                            return Some(self.about_search_key(session, wish))
                        }
                        _ => session.pending = None,
                    }
                }
                // "Delete it?" "Keep it."
                None if resolution::only_keep(text) => {
                    return Some(self.settle(session, pending, Confirmation::No, progress));
                }
                // Anything else is a new request, and the old one is dropped.
                None => self.log("INFO", "pending request dropped"),
            }
        } else {
            match confirmation(text) {
                // Nothing was asked, so there is nothing to guess.
                None if resolution::only_keep(text) => {
                    return Some(Reply::say(voice::yes_to_what()))
                }
                Some(Confirmation::No) => return Some(Reply::say(t!("engine.okay"))),
                Some(_) if self.may_look_up.is_some() => {
                    if let Some(reply) = self.about_looking_up(session, "look it up", progress) {
                        return Some(reply);
                    }
                }
                // It is done, and they are glad: no reason to take it back.
                Some(_)
                    if !session.choices.is_empty() && session.choices.iter().all(takes_it_back) =>
                {
                    return Some(Reply::say(t!("engine.okay")));
                }
                // One button is an offer, and this takes it.
                Some(_)
                    if session.choices.iter().filter(|c| !takes_it_back(c)).count() == 1
                        || session.choices.iter().any(|c| c.say == "no") =>
                {
                    // An "Undo" may stand before it, and is never meant by a yes.
                    let first = session.choices.iter().position(|c| !takes_it_back(c));
                    let only = session.choices.remove(first.unwrap_or(0)).say;
                    return Some(self.press(session, &only, progress));
                }
                // I did ask, in my own words, and a yes goes on from there.
                Some(_) if self.asked_in_talk == Some(self.asked_so_far - 1) => {
                    return Some(self.without_an_ai(session, text, progress))
                }
                Some(_) if self.asked_last() => {
                    return Some(Reply::say(t!("voice.what_will_it_be")))
                }
                Some(_) => return Some(Reply::say(voice::yes_to_what())),
                None => {}
            }
        }
        // The number on a button is that button, whatever was talked about
        // before it.
        if let Some(say) = numbered(text, &session.choices) {
            session.choices.clear();
            return Some(self.press(session, &say, progress));
        }
        let slipped = text.trim().parse().is_ok_and(|n: usize| n > 0 && n < 30);
        let talking = self.asked_in_talk == Some(self.asked_so_far.saturating_sub(1));
        if slipped && session.pending.is_none() && session.choices.len() > 1 && !talking {
            let count = session.choices.len();
            return Some(Reply {
                choices: std::mem::take(&mut session.choices),
                ..Reply::ask_back(t!("engine.only_so_many", count = count))
            });
        }
        if session.pending.is_none() && !is_known_exactly(text) {
            if let Some(say) = session.earlier_button(text) {
                return Some(self.press(session, &say, progress));
            }
        }
        // The greeting asked, and this is the first thing said after it.
        if asked_in_the_greeting {
            if let Some(see) = commands::answer(text) {
                return Some(self.see_the_terminal(see));
            }
        }
        None
    }

    /// One order that says all there is to say, from a tool, a button, the menu
    /// or a phrase of theirs.
    pub(super) fn do_the_order(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        let before = self.data_before;
        if let Some(ask) = preferences::word_for_word(text) {
            return self.change_setting(&ask);
        }
        if let Some(reply) = self.how_it_was_worked_out(text) {
            return reply;
        }
        if let Some(yes) = goes_along::understand(text) {
            return self.asks_before_the_cloud(yes);
        }
        if let Some(reply) = self.asks_into_a_closed_one(text) {
            return reply;
        }
        // The buttons of the frustration log, in their own words.
        if let Some(reply) = self.about_frustrations(text) {
            return reply;
        }
        if !self.in_a_shortcut {
            // Keys that are pressed together come before words that are typed.
            let bare = unwrapped(text).map(|(bare, _)| bare);
            if let Some(wish) = hot_keys::understand(bare.as_deref().unwrap_or(text)) {
                return self.hot_keys(session, wish);
            }
            if let Some(wish) = self.wants_a_shortcut(text) {
                return self.do_with_shortcuts(session, wish);
            }
        }
        if let Some(wish) = typed_in::understand(text) {
            return self.type_it_in(session, wish);
        }
        if let Some(asked) = did_that::understand(text) {
            return self.why_i_did_that(&asked);
        }
        if let Some(asked) = did_that::asks_what_he_did(text) {
            return self.what_i_just_did(&asked);
        }
        if let Some(reply) = self.desktops(session, text, progress) {
            return reply;
        }
        if let Some(wish) = self.timer_wish(text) {
            return self.timers(session, wish);
        }
        let bare = unwrapped(text).map(|(bare, _)| bare);
        if let Some(wish) = commands::understand(bare.as_deref().unwrap_or(text)) {
            self.data_subject = Some(my_data::What::Commands);
            return self.commands(session, wish);
        }
        if let Some(wish) = again::understand(text).filter(|_| !is_plain_undo(text)) {
            if let Some(reply) = self.once_more(session, wish, progress) {
                return reply;
            }
        }
        let in_the_menu = self.by_menu && self.pressed;
        if let Some(wish) = save_it::understand(text) {
            if let Some(reply) = self.save_a_copy(wish) {
                return reply;
            }
        }
        // Undo goes back through everything, one step at a time.
        if !is_plain_undo(text) && !in_the_menu {
            if let Some(reply) = self.about_what_was_dropped(session, text, progress) {
                return reply;
            }
            if let Some(reply) = self.about_a_web_page(session, text, progress) {
                session.choices = reply.choices.clone();
                return reply;
            }
            if let Some(reply) = self.about_a_background(text) {
                session.choices = reply.choices.clone();
                return reply;
            }
            if let Some(reply) = self.about_getting_a_picture(text, progress) {
                session.choices = reply.choices.clone();
                return reply;
            }
            if let Some(reply) = self.about_a_picture(session, text, progress) {
                session.choices = reply.choices.clone();
                return reply;
            }
        }
        if let Some(reply) = self.about_their_ways(text) {
            return reply;
        }
        if let Some(reply) = self.about_looking_up(session, text, progress) {
            return reply;
        }
        if let Some(yes) = reads_at_once::may_take_over(text) {
            return self.lets_the_one_here_go_on(yes);
        }
        if let Some(yes) = reads_at_once::may_offer_the_cloud(text) {
            return self.offers_the_cloud(yes);
        }
        if let Some(wish) = reads_at_once::understand(text) {
            return self.reads_at_once(wish, progress);
        }
        if let Some(how) = few_words::understand(text) {
            return self.set_after_a_change(how);
        }
        if let Some(how) = thinking::understand(text) {
            return self.set_thinking(how);
        }
        if let Some(open) = get_picture::open_or_only_show(text) {
            return self.set_open_pictures(open);
        }
        if let Some(how) = speaking_up::how_much(text) {
            return self.set_brings_up(how);
        }
        if let Some(reply) = self.about_what_came_up(session, text, progress) {
            return reply;
        }
        if let Some(list) = session.behind.take().filter(|_| text == running::SHOW) {
            return Reply::say(voice::here_it_is()).details(list);
        }
        if let Some(name) = self.first_name(text).filter(|_| self.first_words) {
            let reply = self.learn(session, Lesson::CallMe(name));
            if let Some(reply) = self.set_up_the_model(session, &reply.text, progress) {
                if reply.asks || !self.may_ask_for_the_terminal() {
                    return reply;
                }
                return self.ask_for_the_terminal(session, reply);
            }
            if self.may_ask_for_the_terminal() {
                return self.ask_for_the_terminal(session, reply);
            }
            return reply
                .choice(t!("engine.what_can_you_do_2"), "what can you do?")
                .choice(t!("engine.what_do_you_keep"), "what do you store?")
                .choice(t!("engine.thats_not_my_name"), "forget my name");
        }
        if let Some(picked) = pick(text, &session.choices) {
            session.choices.clear();
            return self.press(session, &picked, progress);
        }
        // Only right after it, and once more after that.
        let last = self
            .relabelled
            .filter(|(_, at)| self.asked_so_far - at <= 2);
        let last = last.map(|(piece, _)| piece);
        let on_the_screen = self.on_the_screen(session);
        if let Some(wish) = relabel::understand(text, &Theme::load(), &on_the_screen, last) {
            return self.relabel(wish);
        }
        if let Some(told) = told::read(text, self.spoken_of().as_deref()) {
            return self.be_told(session, told);
        }
        if let Some(shown) = mic_button::understand(text) {
            return self.show_mic_button(shown);
        }
        if let Some(shown) = close_button::understand(text, self.in_the_menu) {
            return self.show_the_x(shown);
        }
        if let Some(goes) = after_drop::understand(text) {
            return self.change_setting(&after_drop::ask(goes));
        }
        if let Some(own) = own_desktop::understand(text) {
            return self.own_desktop(own);
        }
        if let Some((action, asks)) = going::understand(text) {
            return self.go_without_asking(action, asks);
        }
        if let Some(wish) = permissions::understand(text) {
            return self.set_bash(wish);
        }
        if let Some(wish) = tools_tab::understand(text) {
            return self.switch_a_tool(session, wish);
        }
        if let Some(wish) = one_password::understand(text) {
            return self.password_wish(wish);
        }
        if let Some(wish) = drawn_here::understand(text) {
            return self.draw_apart(wish.apart);
        }
        if let Some(wish) = asked_first::understand(text) {
            return self.asked_first(&wish);
        }
        if let Some(wish) = beside_time::understand(text) {
            return self.set_beside_time(wish);
        }
        let bare = unwrapped(text).map(|(bare, _)| bare);
        if let Some(wish) = clock::understand(bare.as_deref().unwrap_or(text)) {
            return self.set_clock(wish);
        }
        if let Some(wish) = runs_on::understand(text) {
            return self.what_i_run_on(wish);
        }
        // Only while one runs. Else it is an app like any other.
        if let Some((wish, said)) = players::understand(bare.as_deref().unwrap_or(text)) {
            let reply = match wish {
                players::Wish::Close => self.close_player(&said),
                players::Wish::Show => self.show_player(&said),
            };
            if let Some(reply) = reply {
                return reply;
            }
        }
        if let Some(any) = suggest::any_of(text) {
            if let Some(reply) = self.play_any(session, any, progress) {
                return reply;
            }
        }
        let wish = || self.another_suggestion(text);
        if let Some(wish) = suggest::understand(text).or_else(wish) {
            return self.suggest(session, wish, progress);
        }
        if let Some(wish) = firewall::understand(text) {
            return self.firewall(session, wish, progress);
        }
        if let Some(wish) = night_light::understand(text) {
            return self.night_light(wish);
        }
        if let Some(name) = computer_name::understand(text) {
            return self.name_the_computer(session, &name, progress);
        }
        if let Some(wish) = time_zone::understand(text) {
            return self.time_zone(session, &wish, progress);
        }
        if let Some(wish) = networks::understand(text) {
            return self.networks(session, &wish, progress);
        }
        if let Some(wish) = app_notices::understand(text) {
            return self.app_notices(&wish);
        }
        if let Some(wish) = power_mode::understand(text) {
            return self.power_mode(session, wish, progress);
        }
        if let Some(wish) = sound_devices::understand(text) {
            return self.sound_device(session, &wish, progress);
        }
        if let Some(wish) = dns::understand(text) {
            return self.dns(wish);
        }
        if let Some(last) = finish::understand(text) {
            return self.finish_up(session, last);
        }
        if news::understand(text) {
            return self.whats_new();
        }
        if wifi_password::understand(text) {
            return self.wifi_password();
        }
        if let Some(name) = documents::named(text) {
            return match self.file_as_evidence(session, &name) {
                Ok(one) => {
                    session.results = vec![one.clone()];
                    self.read_documents(session, text, vec![one], progress)
                }
                Err(reply) => *reply,
            };
        }
        if let Some(which) = said_before::understand(text) {
            return self.said_before(which);
        }
        if let Some(part) = help_menu::understand(text) {
            let says = match part == help_menu::HELP {
                true => abilities::skills(),
                false => self.what_this_is_in_words(),
            };
            return Reply {
                menu: Some(part.to_string()),
                ..says
            };
        }
        if let Some(wanted) = menu::understand(text) {
            return self.show_the_menu(&wanted);
        }
        if setup_screen::understand(text) {
            return self.go_to_the_setup_screen(session);
        }
        if firmware::understand(text) {
            return self.newer_firmware();
        }
        if let Some(wish) = folder_levels::understand(text) {
            session.pending = None;
            session.results.clear();
            return self.set_level(wish);
        }
        if let Some(wish) = read_in::understand(text) {
            return self.folders_to_read(session, wish);
        }
        if let Some(wish) = in_use::understand(text) {
            return self.who_uses(wish);
        }
        if let Some(wish) = sends::understand(text) {
            return self.what_is_sent(session, wish, progress);
        }
        if let Some(wish) = stays::understand(text) {
            return self.settings_that_moved(wish);
        }
        if let Some(wish) = resolution::understand(text) {
            if let Some(reply) = self.resolution(session, &wish) {
                return reply;
            }
        }
        if installers::finishes_later(text) {
            return Reply::say(t!("installers.fine_later"));
        }
        if let Some(wish) = installers::understand(text) {
            return self.installers(session, &wish, text, progress);
        }
        if let Some(wish) = backup::understand(text) {
            return self.backup(session, wish, progress);
        }
        if let Some(wish) = snapshots::understand(text) {
            return self.snapshots(session, wish, progress);
        }
        if let Some(wish) = housekeeping::understand(text) {
            return self.housekeeping(session, wish, progress);
        }
        // "My car is slow" is no question for here.
        let asked_when = session.choices.iter().any(|c| c.say == super::slow::ALWAYS);
        let slow = super::slow::understand(text)
            .or_else(|| super::slow::answered(text).filter(|_| asked_when));
        let slow = slow.filter(|wish| match wish {
            super::slow::Wish::App(name) => self.is_an_app(name) || self.runs_by_name(name),
            _ => true,
        });
        if let Some(wish) = slow {
            return self.about_being_slow(session, &wish);
        }
        if let Some(when) = was_busy::understand(text) {
            return self.what_was_busy(&when);
        }
        if let Some(wish) = shape::understand(text) {
            return self.set_the_shape(wish);
        }
        if let Some(wish) = back_then::understand(text) {
            return self.about_back_then(session, &wish);
        }
        if let Some(wish) = changed::understand(text) {
            if let Some(reply) = self.what_changed(&wish, progress) {
                return reply;
            }
        }
        if let Some(wish) = workspaces::understand(text) {
            return self.send_window(&wish);
        }
        if let Some(wish) = layouts::understand(text) {
            return self.layouts(wish);
        }
        if let Some(wish) = bookmarks::understand(text) {
            if let Some(reply) = self.bookmarks(session, wish) {
                return reply;
            }
        }
        if let Some(always) = bookmarks::connects_the_share(text) {
            return self.connect_the_share(session, always);
        }
        match places::understand(text) {
            Some(places::Wish::Open(place)) => {
                if let Some(reply) = self.open_place(place) {
                    return reply;
                }
            }
            Some(places::Wish::WhatIsInTheTrash) => return self.show_trash(false),
            Some(places::Wish::LostAFile) => return self.show_trash(true),
            Some(places::Wish::EmptyTheTrash) if text.trim() != EMPTY_THE_TRASH => {
                return self.do_the_order(session, EMPTY_THE_TRASH, progress);
            }
            _ => {}
        }
        if let Some(parts) = open_parts::read(text, &(self.parts.apps)()) {
            if let Some(reply) = self.open_in_parts(&parts) {
                return reply;
            }
        }
        if let Some(wish) = speaks::understand(text) {
            return self.speak_a_language(wish);
        }
        if let Some(wish) = temper::understand(text) {
            return self.temper(wish, self.learned.brief());
        }
        if searching::asks_how_it_works(text) {
            return self.how_searching_is();
        }
        if let Some(reply) = self.about_this(session, text, progress) {
            return reply;
        }
        let bare = unwrapped(text).map(|(bare, _)| bare);
        if let Some(wish) = private_chat::understand(bare.as_deref().unwrap_or(text)) {
            return self.private_chat(wish);
        }
        if self.is_private() {
            let text = bare.as_deref().unwrap_or(text);
            if private_chat::ends_this(text) {
                return self.end_private();
            }
            if private_chat::asks_if_kept(text) {
                return self.private_chat(private_chat::Wish::IsIt);
            }
        }
        if let Some(reply) = self.ask_to_leave_private(session, text) {
            return reply;
        }
        if let Some(folder) = names::folder_named(text) {
            let same = (self.parts.apps)()
                .into_iter()
                .find(|app| app.name.to_lowercase() == text.trim().to_lowercase());
            if let Some(app) = same {
                return Reply::ask_back(t!(
                    "engine.the_folder_or_the_app",
                    folder = folder,
                    name = app.name
                ))
                .choice(t!("engine.the_folder"), format!("open my {folder} folder"))
                .choice(t!("engine.the_app"), format!("open {}", app.name));
            }
            if let Some(reply) = self.open_named_folder(folder) {
                return reply;
            }
        }
        if let Some((name, wish)) = setups::understand(text) {
            let known = self.parts.setups.all().contains_key(&name);
            if known || !matches!(wish, Wish::Open { sure: false } | Wish::Show) {
                return self.setup(session, &name, wish);
            }
        }
        if let Some(asked) = my_data::understand(text, before) {
            self.data_subject = Some(asked.0);
            let answer = self.about_their_data(asked);
            return Reply::say(match self.is_private() {
                true => t!("engine.nothing_from_this_private_chat_is", answer = answer),
                false => answer,
            })
            .for_anyone();
        }
        if let Some(wish) = look::understand(text) {
            return self.sight(session, wish, progress);
        }
        if let Some(wish) = old_chats::understand(text) {
            return self.old_chats(session, wish, progress);
        }
        if let Some(wish) = chats::understand(bare.as_deref().unwrap_or(text)) {
            return self.chats(session, wish);
        }
        if let Some(wish) = copying::understand(bare.as_deref().unwrap_or(text)) {
            return self.copy(wish);
        }
        if let Some(share) = place::shares(bare.as_deref().unwrap_or(text)) {
            return self.place(share);
        }
        if let Some(wish) = super::one_color::understand(bare.as_deref().unwrap_or(text)) {
            return self.one_color(&wish);
        }
        if let Some(wish) = dress::understand(bare.as_deref().unwrap_or(text)) {
            return self.dress(wish);
        }
        if let Some(wish) = super::players::on_the_line(bare.as_deref().unwrap_or(text)) {
            return self.the_player_line(wish);
        }
        if let Some(on_top) = copying::newest_on_top(bare.as_deref().unwrap_or(text)) {
            return self.put_newest(on_top);
        }
        if let Some(reply) = self.put_own_part(bare.as_deref().unwrap_or(text)) {
            return reply;
        }
        if let Some(wish) = pieces::understand(bare.as_deref().unwrap_or(text)) {
            return match wish {
                pieces::Wish::TimeOrClock if self.clock_is_there() => {
                    self.do_the_order(session, "what time is it", progress)
                }
                wish => self.pieces(wish),
            };
        }
        if let Some(to) = browser::understand(text) {
            if let browser::To::Search(words, None) = &to {
                if let Some(told) = self.told_from_the_web(words, progress) {
                    return told;
                }
            }
            return self.browse(&to);
        }
        if let Some(wish) = open_key::understand(bare.as_deref().unwrap_or(text)) {
            return self.open_key(wish);
        }
        if let Some(where_to) = place::understand(bare.as_deref().unwrap_or(text)) {
            return self.place(where_to);
        }
        if let Some(wish) = icon_sizes::understand(text) {
            return self.icon_size(&wish);
        }
        if let Some(wish) = icons::understand(bare.as_deref().unwrap_or(text)) {
            if let Some(reply) = self.icon(&wish) {
                return reply;
            }
        }
        if let Some(thing) = set_now::understand(bare.as_deref().unwrap_or(text)) {
            return self.how_it_is(&thing);
        }
        // Another way to say something I know, or a small thing of its own.
        let reworded = everyday::reword(text);
        let away = self.cwd(session) != self.parts.home;
        if away && reworded.as_deref() == Some("open home") {
            return self.bash(session, "cd ~", progress);
        }
        let text = reworded.as_deref().unwrap_or(text);
        if let Some(ask) = everyday::understand(text) {
            return self.everyday(session, ask, progress);
        }
        let planned = session.just_planned.take();
        match schedule::about_plans(text) {
            Some(schedule::Asks::Show) => return self.show_plans(),
            Some(schedule::Asks::Cancel(which)) => {
                // "Delete house plan" can be about a drawing.
                let a_file = matches!(which, schedule::Which::About(_))
                    && !self.has_a_plan(&which)
                    && matches!(
                        understand(text),
                        Some(Intent::Files(FileChange::Trash { what, .. }))
                            if !self.files_with_words(&what).is_empty()
                    );
                if !a_file {
                    return self.cancel_plans(&which);
                }
            }
            None => {}
        }
        // "Remind me to call Ann at 5" has a time, so it is a plan.
        let draft = schedule::understand(text).filter(|draft| !self.is_about_now(draft));
        let to_do = to_do::understand(text)
            .filter(|ask| draft.is_none() || matches!(ask, to_do::Ask::RemindOf(..)));
        if let Some(ask) = to_do {
            if let Some(reply) = self.do_with_to_dos(session, ask, text) {
                return reply;
            }
        }
        if let Some(draft) = draft {
            return self.schedule(session, draft);
        }
        let this_year = chrono::Datelike::year(&chrono::Local::now());
        if let Some(wish) = make::understand(text, this_year) {
            return self.make(session, wish);
        }
        let intent = understand(text);
        if let (Some(id), Some(Intent::PutBack(PutBack::Last))) = (planned, &intent) {
            return self.cancel_plans(&schedule::Which::Number(id));
        }
        if intent.is_none() {
            if let Some(reply) = self.undo_by_name(text) {
                return reply;
            }
        }
        // Something they told me beats a search: "where did I put the spare
        // key". Asking for the chats themselves is another matter.
        if !matches!(intent, Some(Intent::SearchChats(_))) {
            if let Some(answer) = self.learned.recall(text) {
                return Reply::say(answer);
            }
        }
        if let Some((name, true)) = whereis::asked(text) {
            if let Some(reply) = self.where_is(session, &name, true) {
                return reply;
            }
        }
        let intent = match intent {
            Some(Intent::Play(playing::Wish::Play(play))) if !play.sure => {
                if let Some(reply) = self.play_if_there(session, play, progress) {
                    return reply;
                }
                None
            }
            other => other,
        };
        let folders = matches!(
            intent,
            None | Some(Intent::Files(FileChange::MakeFolder { .. }))
        );
        if folders && make::describes_folders(text) {
            if let Some(tree) = self.read_tree(text, progress) {
                return self.make(session, Making::Tree(tree));
            }
        }
        if let Some(intent) = intent {
            return self.act(session, intent, progress);
        }
        // The same request in a politer or more careful wrapping.
        if let Some((bare, only_asks)) = unwrapped(text).filter(|(bare, _)| is_built_in(bare)) {
            if only_asks {
                return Reply::say(t!("engine.yes_i_can")).choice(t!("engine.do_it"), bare);
            }
            return self.do_the_order(session, &bare, progress);
        }
        if let Some(lesson) = self.learned.notice(text) {
            return self.learn(session, lesson);
        }
        // Only the name of a program, like in a search box.
        if let Some(app) = apps::only_a_name(text, &(self.parts.apps)()) {
            return self.open(session, &app, progress);
        }
        if about::asks_which_version(text) {
            return Reply::say(which_version()).for_anyone();
        }
        if let Some((name, _)) = whereis::asked(text) {
            if let Some(reply) = self.where_is(session, &name, false) {
                return reply;
            }
        }
        self.with_the_nearest(text, Reply::missed(t!("without_an_ai.no_such_order")))
    }

    // -- acting -----------------------------------------------------------

    pub(super) fn act(
        &mut self,
        session: &mut Session,
        intent: Intent,
        progress: OnProgress,
    ) -> Reply {
        // These answers name nothing of the user's own.
        let for_anyone = matches!(
            intent,
            Intent::System(_)
                | Intent::Change(_)
                | Intent::Scale(_)
                | Intent::Power(_)
                | Intent::RestartTalkos
                | Intent::Fact(_)
                | Intent::Speak(_)
                | Intent::Voice(_)
                | Intent::SetMode(_)
                | Intent::Ask(_)
                | Intent::Typos(_)
                | Intent::Approve(..)
                | Intent::ShowCommands(_)
                | Intent::WhichSettings
                | Intent::Calculate(_)
                | Intent::Weather(_)
                | Intent::NewChat
                | Intent::Help
                | Intent::AllSkills
                | Intent::SkillsIn(_)
                | Intent::Installed
        ) && !matches!(intent, Intent::Fact(Fact::FolderSize(_)));
        let mut reply = self.carry_out(session, intent, progress);
        reply.anyones |= for_anyone;
        reply
    }

    fn carry_out(&mut self, session: &mut Session, intent: Intent, progress: OnProgress) -> Reply {
        match intent {
            Intent::Open(target) => {
                // The one that runs, before any other app with that word.
                let runs = match target.to_lowercase().contains("player") {
                    true => self.show_player(&target),
                    false => None,
                };
                match runs {
                    Some(reply) => reply,
                    None => self.open(session, &target, progress),
                }
            }
            Intent::FindFiles(request) => self.find_files(session, &request),
            Intent::SearchInFiles(topic) => self.search_in_files(session, &topic),
            Intent::SearchChats(topic) => self.search_chats(session, &topic),
            // To play is an order for music, whether or not something waits for it.
            Intent::System(SystemAction::Playing(true)) => {
                let goes_on = self.switch(&SystemAction::Playing(true));
                let all = suggest::any_of("play my music").filter(|_| !goes_on.ok);
                let begins = all.and_then(|all| self.play_any(session, all, progress));
                begins.unwrap_or(goes_on)
            }
            Intent::System(action) => self.switch(&action),
            Intent::Change(ask) => self.change_setting(&ask),
            Intent::ShowWindows => self.show_windows(),
            Intent::ToWindow(said) => {
                let general = players::means_the_player(&said);
                let shown = match general {
                    true => self.show_player(&said),
                    false => self.switch_window(&said),
                };
                match shown.or_else(|| self.show_player(&said).filter(|_| !general)) {
                    Some(reply) => reply,
                    // Not open yet, so opening it is what was meant.
                    None => self.open(session, &said, progress),
                }
            }
            Intent::Windows(order) => self.order_windows(session, order, progress),
            Intent::Scale(zoom) => self.scale(session, zoom),
            Intent::PutBack(what) => self.put_back(session, &what),
            Intent::WhatYouChanged => self.what_i_changed(),
            Intent::Power(action) => self.power(session, action),
            Intent::RestartTalkos => {
                self.run_quietly(
                    "setsid -f sh -c 'sleep 1; if pgrep -x talkos-overlay >/dev/null; \
                     then talkos-overlay --restart; \
                     else systemctl --user restart talkosd.service; fi' >/dev/null 2>&1",
                );
                Reply::say(t!("engine.back_in_a_second"))
            }
            Intent::Fact(fact) => self.fact(session, &fact),
            Intent::Installed => when_installed(),
            Intent::Files(change) => self.change_files(session, change),
            Intent::Command(command) => self.propose_command(session, &command, progress),
            Intent::Recipe { summary, command } => {
                let command = self.where_it_is(command);
                // Into a folder of its own, so that nothing that is there
                // already gets written over.
                if let Some(file) = recipes::spills(&command) {
                    let place = self.cwd(session).join(paths::expand_home(&file));
                    return match place.is_file() {
                        true => self.unpack(session, &place),
                        false => Reply::missed(t!("recipes.not_there", what = file)),
                    };
                }
                // Packing nothing makes an empty file and no complaint.
                if let Some(what) = recipes::packs(&command) {
                    if !self.look_up(&format!("test -e {what}")).success() {
                        let what = what.trim_matches('\'');
                        return Reply::missed(t!("recipes.not_there", what = what));
                    }
                }
                let mut plan = Plan::new(summary, vec![command]);
                plan.undo = recipes::undo_for(&plan.commands[0]);
                self.propose(session, plan, progress)
            }
            Intent::DescribeCommand(command) => self.describe_command(session, &command, progress),
            Intent::ExplainFailure => self.explain_failure(session, false, progress),
            Intent::FixFailure => self.fix_failure(session, progress),
            Intent::Explain(what) => self.explain(session, what, progress),
            Intent::InspectSelf(question) => self.inspect_self(session, &question, progress),
            Intent::ImproveSelf(request) => self.improve_self(session, &request, progress),
            Intent::UndoSelfChange => self.undo_self_change(session),
            Intent::Learn(lesson) => self.learn(session, lesson),
            Intent::ShowStores => {
                let strays = stores::strays();
                let mut lines = stores::list();
                lines.extend(strays.iter().map(|s| t!("engine.not_mine", s = s)));
                Reply::say(t!(
                    "engine.this_is_all_i_keep_in",
                    data_dir = paths::friendly(&paths::data_dir())
                ))
                .details(lines.join("\n"))
                .choice(
                    t!("engine.what_you_know_about_me"),
                    "what do you know about me",
                )
                .choice(t!("engine.delete_your_data"), "delete my data")
            }
            Intent::Boxes(page) => self.open_the_boxes(page),
            Intent::WhatYouKnow => self.what_you_know(),
            Intent::WhatFrustratedThem => self.what_frustrated_them(),
            Intent::WhatHeRead(wish) => self.about_what_he_read(wish),
            Intent::Forget(words) => self.forget(session, &words),
            Intent::SetMode(mode) => self.set_mode(session, mode, progress),
            Intent::AskCloud(question) => self.ask_the_cloud(session, question, progress),
            Intent::Voice(wish) => self.change_voice(session, wish, progress),
            Intent::Key(wish) => self.about_key(session, wish),
            Intent::SearchKey(wish) => self.about_search_key(session, wish),
            Intent::Speak(on) => self.set_voice(
                |v| v.speak = on,
                if on {
                    voice::speaking()
                } else {
                    voice::quiet()
                },
            ),
            Intent::Ask(how) => self.set_asking(how),
            Intent::Typos(how) => self.set_typos(how),
            Intent::Approve(kind, on) => self.approve(kind, on),
            Intent::ShowCommands(how) => self.set_showing(how),
            Intent::WhatYouRan => self.what_i_ran(),
            Intent::WhichSettings => which_settings(),
            Intent::WatchTerminal(on) => {
                self.see_the_terminal(if on { See::Always } else { See::Never })
            }
            Intent::Listen(on) => self.set_voice(|v| v.listen = on, voice::microphone(on)),
            Intent::WhatWasSent => self.what_was_sent(),
            Intent::ReadFolder(folder) => self.read_folder(session, &folder, None),
            Intent::ForgetFolder(folder) => self.forget_folder(session, &folder),
            Intent::Calculate(expression) => self.calculate(&expression),
            Intent::Weather(place) => self.weather(session, place),
            Intent::Play(wish) => self.playing(session, wish, progress),
            Intent::TakeOut(name) => self.take_out(&name),
            Intent::Default(wish) => self.set_default(wish),
            Intent::NewChat => self.new_chat(),
            Intent::Help => abilities::skills(),
            Intent::SkillsIn(group) => abilities::in_group(&group),
            Intent::AllSkills => abilities::all_skills(),
            Intent::Several(intents) => self.several(session, intents, progress),
        }
    }

    fn several(
        &mut self,
        session: &mut Session,
        intents: Vec<Intent>,
        progress: OnProgress,
    ) -> Reply {
        let mut all = Reply::say("");
        let mut said = Vec::new();
        for intent in intents {
            let reply = self.act(session, intent, progress);
            said.push(reply.text);
            all.ok &= reply.ok;
            all.step_aside |= reply.step_aside;
            all.choices = reply.choices;
            all.asks = reply.asks;
            if let Some(details) = reply.details {
                let so_far = all.details.take().map(|d| d + "\n").unwrap_or_default();
                all.details = Some(so_far + &details);
            }
            // The rest would run before the user has answered.
            if all.asks || !all.ok {
                break;
            }
        }
        all.text = said.join(" ");
        all
    }

    fn settle(
        &mut self,
        session: &mut Session,
        pending: Pending,
        answer: Confirmation,
        progress: OnProgress,
    ) -> Reply {
        if answer == Confirmation::No {
            if let Pending::AnotherOne(lesson) = pending {
                return self.keep_lesson(lesson, false);
            }
            if let Pending::OldTalk(asked) = pending {
                return self.after_old_talk(session, &asked, false, progress);
            }
            if let Pending::GoesAlong(asked) = pending {
                return self.after_going_along(session, &asked, false, progress);
            }
            if let Pending::SelfTry(proposal) | Pending::SelfChange(proposal) = &pending {
                proposal.discard();
            }
            // Without the list, the number will do.
            if let Pending::GetEpisodes(groups, play) = pending {
                return self.which_number(
                    session,
                    &groups,
                    *play,
                    t!("engine.okay_nothing_was_sent"),
                );
            }
            // No to the cloud is no to the cloud, and not to what they asked.
            if self.brain.could_do_it_here() && !self.brain.private {
                if let Pending::Send { question, private } = pending {
                    self.brain.here_this_time = true;
                    let reply = self.finish_answer(session, question, false, private, progress);
                    self.brain.here_this_time = false;
                    return reply;
                }
            }
            return Reply::say(voice::left_alone());
        }
        session.said_yes_to = pending.lines();
        match pending {
            Pending::SeeTerminal => self.see_the_terminal(See::Always),
            Pending::Offered(request) => self.as_settled(session, &request, progress),
            Pending::OfferedWhole(request) => {
                self.on_a_button = Some(request.clone());
                self.as_settled(session, &request, progress)
            }
            Pending::OldTalk(asked) => self.after_old_talk(session, &asked, true, progress),
            Pending::GoesAlong(asked) => self.after_going_along(session, &asked, true, progress),
            Pending::HotKey(combo, does) => self.take_the_key(session, combo, does),
            Pending::ReadIn(path, then) => self.read_in_after_yes(session, &path, then, progress),
            Pending::Commands(keep) => self.keep_commands(keep),
            Pending::Key(what_for) => match answer {
                Confirmation::No => Reply::say(t!("engine.okay_then_i_stay_with_whats")),
                _ => self.ask_for_key(session, what_for),
            },
            Pending::Plan(plan) => {
                // Said about the folder it was asked in, wherever it goes.
                let may = may_go_unasked(&plan, &self.here(session));
                let mut reply = self.run_plan(session, &plan, progress);
                if reply.ok {
                    reply.text.push_str(&self.dont_ask_again(may, answer));
                }
                reply
            }
            Pending::Size => self.keep_the_size(true),
            Pending::Remove(_, trashes) => self.run_plan(session, &trashes, progress),
            Pending::LookThere(places, play) => {
                self.look_there_and_play(session, &places, *play, progress)
            }
            Pending::GetEpisodes(groups, play) => {
                self.get_episodes(session, &groups, *play, progress)
            }
            Pending::WhichNumber(group, play) => {
                session.pending = Some(Pending::WhichNumber(group, play));
                Reply::ask_back(t!("engine.which_number_is_it"))
            }
            Pending::PlayAfter(plan, play) => {
                let reply = self.run_plan(session, &plan, progress);
                match reply.ok {
                    true => self.after_that(session, &plan, *play, progress),
                    false => reply,
                }
            }
            Pending::Then(plan, asked) => {
                let reply = self.run_plan(session, &plan, progress);
                if !reply.ok {
                    return reply;
                }
                progress(Progress::Doing(
                    t!("engine.waiting_for_it_to_be_ready").into(),
                ));
                if !super::get_model::comes_back(&self.parts.models_from) {
                    return Reply::sorry(t!("engine.it_started_but_it_doesnt_answer"));
                }
                self.answer(session, &asked, progress)
            }
            Pending::First(plan, said) => {
                let reply = self.run_plan(session, &plan, progress);
                match reply.ok {
                    true => self.after_connecting(session, &plan, &said, progress),
                    false => reply,
                }
            }
            Pending::SettingsBack(all) => self.set_like_then(ALL_SETTINGS, all),
            Pending::Room(plan, before) => {
                let reply = self.run_plan(session, &plan, progress);
                self.more_room(before, reply)
            }
            Pending::GetModel(needs) | Pending::FirstModel(needs) => {
                self.get_the_model(session, needs, progress)
            }
            Pending::Power(action) => {
                // Written down first: right after this, nobody is here.
                let says = match (answer, always::going(action)) {
                    (Confirmation::Always, Some(allowed)) => {
                        self.dont_ask_again(Some([allowed].into()), answer)
                    }
                    _ => String::new(),
                };
                let mut reply = self.do_power(action);
                reply.text.push_str(&says);
                reply
            }
            Pending::AfterInstalling(plan) => self.wait_and_go_on(session, plan, progress),
            Pending::PowerAfter(plan, last) => self.then_power(session, &plan, last, progress),
            Pending::Send { question, private } => {
                progress(Progress::Doing(t!("engine.asking_the_cloud").into()));
                self.finish_answer(session, question, true, private, progress)
            }
            Pending::OldChats(files) => self.read_old_chats(&files, progress),
            Pending::SelfTry(proposal) => self.test_self_change(session, proposal, progress),
            Pending::SelfChange(proposal) => self.apply_self_change(proposal, progress),
            Pending::UndoSelfChange => self.do_undo_self_change(progress),
            Pending::PutBack(when) => {
                let all = self.parts.undo.all();
                let newest = all.iter().rev().find(|change| !change.undone);
                match newest.is_some_and(|change| change.when == when) {
                    true => self.do_put_back(1, None),
                    false => Reply::say(t!("engine.something_else_came")),
                }
            }
            Pending::Blank(start) => {
                session.pending = Some(Pending::Blank(start));
                Reply::ask_back(t!("engine.which_one_say_its_name"))
            }
            Pending::PaperIn(wanted, folder) => {
                let name = wanted.name.clone().unwrap_or_default();
                self.put_paper(&wanted, &name, &folder)
            }
            Pending::Town(ask) => {
                session.pending = Some(Pending::Town(ask));
                Reply::ask_back(t!("engine.which_town"))
            }
            // A yes is no name, no place and no time.
            Pending::When(draft) => self.schedule(session, draft),
            Pending::Name(wanted) => self.make_paper(session, wanted),
            // "Yes" to "where should they go?" means the first place offered.
            Pending::Tree(tree) => {
                let place = tree.place.clone().or_else(|| Some("Documents".into()));
                self.make(session, Making::Tree(Tree { place, ..tree }))
            }
            Pending::DesktopName(number) => {
                session.pending = Some(Pending::DesktopName(number));
                Reply::ask_back(t!("desktops.just_the_name"))
            }
            Pending::Shortcut(words) => {
                let ask = t!("shortcuts.what_should_it_do", words = words);
                session.pending = Some(Pending::Shortcut(words));
                Reply::ask_back(ask)
            }
            Pending::Setup(name) => {
                session.pending = Some(Pending::Setup(name));
                Reply::ask_back(t!("engine.which_ones_name_them_with_commas"))
            }
            Pending::ForgetEverything => {
                let gone = self.learned.forget_everything(&self.parts.memory);
                self.told_it_is_forgotten(gone)
            }
            Pending::ForgetThese(words) => self.forget_these(&words),
            Pending::DeleteChats(doomed) => self.delete_chats(&doomed, false),
            Pending::Learn(lesson) => self.keep_lesson(lesson, false),
            Pending::AnotherOne(lesson) => self.keep_lesson(lesson, true),
            Pending::Windows { ids, action } => self.finish_windows(&ids, action),
            Pending::Look(ask) => self.look_after_yes(session, &ask, progress),
            Pending::LeavePrivate(then) => {
                self.end_private();
                // A yes to this is no part of the chat before it.
                self.kept_request = false;
                self.answer(session, &then, progress)
            }
            Pending::Write(later) => self.write_after_all(session, later),
            Pending::Job(job) => {
                let here = self.here(session);
                let waiting = job.waiting().map(|plan| may_go_unasked(plan, &here));
                let mut reply = self.after_their_yes(session, *job, progress);
                // Only for what came to something. A step that led nowhere is
                // nothing to run unasked next time.
                if let Some(may) = waiting.filter(|_| reply.ok) {
                    reply.text.push_str(&self.dont_ask_again(may, answer));
                }
                reply
            }
        }
    }

    /// What was typed or pasted as Bash. None of its words mean anything to
    /// me: Bash reads it, and it runs as it stands.
    fn bash(&mut self, session: &mut Session, script: &str, progress: OnProgress) -> Reply {
        if let Some(reply) = self.without_bash_for(script) {
            return reply;
        }
        session.line = Some(script.trim().to_string());
        // A short name of theirs is judged by what it stands for.
        let in_full = their_shell::theirs().in_full(script);
        let script = in_full.as_deref().unwrap_or(script);
        // Where its pages can be turned, it is what was asked for.
        let as_text = match self.draws_here(session) {
            true => None,
            false => whole_screen::as_text(script),
        };
        let script = as_text.as_deref().unwrap_or(script);
        let early = syntax::stops_early(script);
        let Some(wrong) = syntax::check(script) else {
            // Bash would run the half that is there.
            if let Some(last) = early {
                let mut plan = Plan::new(t!("syntax.run_it_anyway"), vec![script.to_string()]);
                plan.typed = true;
                if plan.assess().is_forbidden() {
                    return self.propose_command(session, script, progress);
                }
                session.pending = Some(Pending::Plan(plan));
                let mut reply = Reply::ask(t!("syntax.looks_cut_off", last = last), "yes");
                reply.careful = true;
                return reply.details(script.to_string());
            }
            if let Some(reply) = self.on_a_whole_screen(session, script, progress) {
                return reply;
            }
            return self.propose_command(session, script, progress);
        };
        // Of several lines, nobody knows what the missing ones said.
        if let Some(last) = early.filter(|_| script.lines().count() > 1) {
            return Reply::sorry(t!("syntax.was_cut_off", last = last));
        }
        let nothing_ran = Reply::sorry(t!("engine.nothing_has_run", meaning = wrong.meaning));
        let Some(repaired) = wrong.repaired else {
            return nothing_ran;
        };
        // The way I put it isn't what they typed.
        let plan = Plan::new(t!("engine.run_it_like_this"), vec![repaired.clone()]);
        if plan.assess().is_forbidden()
            || self.under_the_floor(session, &plan).is_some()
            || self.reaches_the_copies(session, &plan)
            || self.reaches_his_rules(session, &plan)
        {
            return nothing_ran;
        }
        let reply = ask_permission(
            t!("engine.did_you_mean_this", meaning = wrong.meaning),
            &plan,
            &self.here(session),
        );
        session.pending = Some(Pending::Plan(plan));
        Reply {
            ok: false,
            ..reply.details(repaired)
        }
    }

    /// Whether a program that draws gets the window it was typed in.
    fn draws_here(&self, session: &Session) -> bool {
        session.is_a_window && !self.settings.window.programs_apart
    }

    /// `htop` can't be drawn in the box for answers. The window gives it all of
    /// its room, and elsewhere its answer as text comes first, where it has one.
    fn on_a_whole_screen(
        &mut self,
        session: &mut Session,
        command: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let needs = whole_screen::needed(command, &diagnose::program_file)?;
        let mut plan = Plan::new(t!("engine.run_this_command"), vec![command.to_string()]);
        plan.typed = true;
        plan.by_enter = true;
        plan.line = session.line.clone();
        // What comes before it and changes something runs here, where it can be
        // looked at, asked and taken back. Only the last part needs a terminal.
        let parts = whole_screen::before_the_last(command);
        let changes =
            |(before, _): &(String, String)| before.lines().any(|line| !only_moves_around(line));
        if let Some((before, last)) = parts.filter(changes) {
            let mut then = plan.clone();
            then.commands = vec![last];
            then.on_a_screen = Some(needs.program);
            plan.commands = vec![before.clone()];
            plan.then = Some(Box::new(then));
            if let Some(mistake) = known_mistake(&before) {
                plan.summary = t!("engine.run_it_anyway", mistake = mistake);
                plan.show_first = true;
            }
            return Some(self.propose(session, plan, progress));
        }
        let live = session.as_typed.take().is_some_and(|c| c == command);
        let alone = whole_screen::before_the_last(command).is_none();
        let here = self.draws_here(session);
        if let Some(once) = needs.once.filter(|_| !live && !here && alone) {
            let mut plan = Plan::new(t!("engine.look_at_what_runs"), vec![once]);
            plan.instead_of = Some(command.to_string());
            let mut reply = self.run_plan(session, &plan, progress);
            if reply.ok {
                session.as_typed = Some(command.to_string());
                reply.text = t!("engine.this_is_how_it_is_right").into();
                return Some(reply.choice(t!("engine.watch_it_live"), format!("$ {command}")));
            }
        }
        plan.on_a_screen = Some(needs.program);
        Some(self.propose(session, plan, progress))
    }

    /// A command with a slip of the finger that was put right. One that only
    /// looks runs at once; what changes something asks, as far as they want.
    /// The safety check decides which it is, on the command as it would run.
    pub(super) fn put_right(
        &mut self,
        session: &mut Session,
        typed: &str,
        found: &Diagnosis,
    ) -> Option<Reply> {
        if !found.is_a_slip || std::mem::replace(&mut session.put_right, true) {
            return None;
        }
        let [command] = found.fix.as_ref()?.commands.as_slice() else {
            return None;
        };
        let mut plan = Plan::new(t!("engine.run_this_command"), vec![command.clone()]);
        plan.typed = true;
        plan.instead_of = Some(typed.to_string());
        // First how it would run here, and then what to think of that.
        let (mut plan, _) = self.fit(session, plan).ok()?;
        if plan.raised || self.under_the_floor(session, &plan).is_some() {
            return None;
        }
        let rating = plan.assess();
        let looks = rating.risk == Risk::ReadOnly && !rating.unsure && !rating.sudo;
        // It is a guess at what was meant, so what goes for good is asked.
        if rating.is_forbidden() || rating.is_destructive() {
            return None;
        }
        let cover = self.cover(session, &plan, &rating);
        // Changes to files need the way back. What isn't about files has none.
        let safe = cover.is_safe() || cover == Cover::NotTheirs;
        let agreed = self.covered_by_always(session, &plan, &rating, &cover);
        let more = self.settings.commands.ask == Asking::More;
        let approved = self.settings.commands.approved;
        let runs = match self.settings.commands.typos {
            Typos::Ask => agreed,
            _ if more => looks || agreed,
            Typos::Looks => looks || agreed || approved.covers(&rating, false, cover.is_safe()),
            Typos::Always => agreed || safe && !rating.unsure && !rating.sudo && !rating.leaves,
        };
        if !runs {
            return None;
        }
        plan.leans_on_a_copy = cover == Cover::Copy;
        plan.typed = true;
        let mut reply = self.run_plan(session, &plan, &mut |_| {});
        reply.ran = Some(command.clone());
        // Nobody learns anything from a slip that is mended without a word.
        reply.text = t!("engine.mended", command = command, says = reply.text);
        Some(reply)
    }

    /// A command the user typed. A mistake they may not see is said first.
    fn propose_command(
        &mut self,
        session: &mut Session,
        command: &str,
        progress: OnProgress,
    ) -> Reply {
        if let Some(reply) = self.without_bash_for(command) {
            return reply;
        }
        if let Some(reply) = self.look_before_a_change(session, command) {
            return reply;
        }
        let mut plan = Plan::new(t!("engine.run_this_command"), vec![command.to_string()]);
        plan.typed = true;
        plan.by_enter = true;
        plan.line = session.line.take();
        // Said a second time, or picked: as it was typed.
        let again = session.as_typed.take().is_some_and(|c| c == command);
        if let Some((why, better)) = better_form(command).filter(|_| !again) {
            session.as_typed = Some(command.to_string());
            return Reply {
                asks: true,
                ..Reply::say(t!("engine.which_one_do_you_want", why = why))
            }
            .choice(&better, format!("$ {better}"))
            .choice(t!("engine.as_i_typed_it"), format!("$ {command}"));
        }
        if let Some(mistake) = known_mistake(command) {
            plan.summary = t!("engine.run_it_anyway", mistake = mistake);
            plan.show_first = true;
        }
        self.propose(session, plan, progress)
    }

    /// Carry out a plan, or ask first when it has to be asked.
    pub(super) fn propose(
        &mut self,
        session: &mut Session,
        plan: Plan,
        progress: OnProgress,
    ) -> Reply {
        let typed = plan.commands.clone();
        let by_hand = plan.typed;
        let (mut plan, notes) = match self.fit(session, plan.clone()) {
            Ok(fitted) => fitted,
            Err((_, problem)) if problem.passes => {
                return self.offer_to_wait(session, plan, progress)
            }
            Err((command, problem)) => return Reply::sorry(problem.meaning).details(command),
        };
        let mut rating = plan.assess();
        if let Some(name) = self.a_program_that_takes_folders(session, &plan) {
            rating.takes_away(t!("safe.its_script_takes_folders", name = name));
        }
        if rating.is_forbidden() {
            return Reply::sorry(t!(
                "engine.i_wont_run_that_one",
                r = rating
                    .reasons
                    .first()
                    .map_or("it could wreck the system", |r| r)
            ))
            .details(plan.commands.join("\n"));
        }
        if let Some(no) = self.kept_out(session, &plan) {
            return no.details(plan.commands.join("\n"));
        }
        // Below everything that can be switched on or agreed to.
        if let Some(fallen) = self.under_the_floor(session, &plan) {
            let shown = plan.commands.join("\n");
            if !by_hand {
                return Reply::sorry(fallen.why()).details(shown);
            }
            // Their own words in Bash are their decision, told loudly.
            plan.over_the_floor = true;
            self.because(t!("did_that.the_floor"));
            let text = t!("floor.run_it_anyway", what = fallen.what());
            session.pending = Some(Pending::Plan(plan));
            return Reply {
                careful: true,
                ..Reply::ask(text, "yes")
            }
            .details(shown);
        }
        // A command changed to fit this computer is no longer what was typed.
        plan.typed &= plan.commands == typed;
        plan.by_a_model |= self.a_model_said_it.get()
            || plan
                .commands
                .iter()
                .any(|line| self.models_lines.borrow().contains(line));
        self.with_a_snapshot_first(&mut plan);
        if plan.by_a_model {
            if !by_hand {
                rating.is_only_read();
            }
            plan.around = around(&plan, rating.risk);
            // What is known to only look may do so there without a question.
            plan.show_first |= plan.around.is_some() && rating.risk > Risk::ReadOnly;
        }
        if self.reaches_the_copies(session, &plan) {
            return Reply::sorry(t!("safe.never_the_copies")).details(plan.commands.join("\n"));
        }
        let author = plan.author();
        let asking = self.settings.commands.ask;
        let cover = match plan.undo {
            Some(_) => Cover::NothingToLose,
            // In a terminal it goes on for as long as they like, and what it
            // did there isn't seen from here.
            None if plan.on_a_screen.is_some() && rating.is_destructive() => {
                Cover::None(Without::Unknown)
            }
            None => self.cover(session, &plan, &rating),
        };
        plan.leans_on_a_copy = cover == Cover::Copy && !plan.for_good;
        let way_back = plan.undo.is_some() && !rating.is_destructive() && asking != Asking::More;
        // Whoever writes a command and presses Enter has said yes to it. Only
        // what would be gone for good is worth a second look.
        let own_words = plan.by_enter && asking != Asking::More;
        let ask = match own_words {
            true => rating.is_destructive() && (!cover.is_safe() || self.is_a_lot(session, &plan)),
            false => {
                !way_back
                    && must_ask(
                        &plan.commands.join(" && "),
                        &rating,
                        author,
                        asking,
                        &Agreed::default(),
                    )
                    || cover == Cover::None(Without::Unnamed)
            }
        };
        let approved = self.settings.commands.approved;
        // The trash is where an approved delete goes, when it can.
        if rating.is_destructive() && plan.typed && approved.deletes {
            if let Some(trash) = self.trash_instead(session, &plan) {
                return self.run_plan(session, &trash, progress);
            }
        }
        // More rights than there were in it is a new question, whatever may go
        // without one.
        let ask = ask || plan.raised;
        let always = !plan.raised
            && (self.covered_by_always(session, &plan, &rating, &cover)
                || approved.covers(&rating, false, cover.is_safe()));
        // What a password opened is only for lines they wrote or saw. So these
        // are shown, and a click is enough where it would be the password.
        let seen_first =
            rating.sudo && !one_job::asks_for_these(&plan.commands) && !session.came_by_hand(&plan);
        // What is worth a look first is shown, whatever was agreed to before.
        if (always || !ask) && !plan.show_first && !seen_first {
            let mut reply = self.run_plan(session, &plan, progress);
            reply.text.insert_str(0, &notes);
            return reply;
        }
        self.because(match asking {
            _ if plan.raised => t!("did_that.more_rights"),
            _ if rating.is_destructive() => t!("did_that.it_goes_for_good"),
            Asking::More => t!("did_that.you_want_to_be_asked"),
            _ if rating.sudo => t!("did_that.its_the_system"),
            _ => t!("did_that.no_way_back"),
        });
        if rating.is_destructive() && plan.typed {
            if let Some(reply) = self.trash_or_for_good(session, &plan) {
                return reply;
            }
        }
        let mut text = notes;
        text.push_str(&format!("{}?", plan.summary.trim_end_matches('.')));
        if rating.sudo && one_job::asks_for_these(&plan.commands) {
            text.push_str(t!("engine.it_needs_your_password"));
        }
        // Not when the question itself says what goes.
        if rating.is_destructive() && !plan.summary.to_lowercase().contains("remove ") {
            let why = rating.reasons.first().map_or("it deletes things", |r| r);
            text.push_str(&t!("engine.careful", why = why));
        }
        if plan.typed && rating.risk >= Risk::Modify {
            if let Some(what) = removing::in_full(&plan.commands, &self.cwd(session)) {
                text.push_str(&t!("engine.this_is_about", what = what));
            }
        }
        let brings =
            !crate::core::exec::package_work::installs(&plan.commands.join(" && ")).is_empty();
        if plan.undo.is_none() {
            text.push_str(match brings && cover == Cover::NotTheirs {
                true => t!("safe.it_can_be_uninstalled"),
                false => cover.in_words(),
            });
        }
        if plan.around.is_some() {
            text.push(' ');
            text.push_str(t!("folder_levels.it_gets_around"));
        }
        let mut reply = ask_permission(text, &plan, &self.here(session));
        reply.careful = rating.is_destructive();
        let preview = plan.commands.join("\n");
        session.pending = Some(Pending::Plan(plan));
        reply.details(preview)
    }

    /// "Yes, always" to a kind of work on files counts while there is a way
    /// back. What would be written over for good is a question again.
    pub(super) fn covered_by_always(
        &self,
        session: &Session,
        plan: &Plan,
        rating: &safety::Assessment,
        cover: &Cover,
    ) -> bool {
        // A program of its own may touch anything, and they said yes to that
        // very line. That these files can't be kept is news.
        let lost = !rating.unsure && matches!(cover, Cover::None(why) if *why != Without::Unknown);
        !lost
            && self.parts.always.covers(
                &plan.commands,
                plan.author(),
                &Spot {
                    folder: &self.where_i_am(session),
                    home: &self.parts.home,
                    // A new folder touches nothing that is there.
                    kept: !matches!(cover, Cover::None(_)),
                },
            )
    }

    /// Fit a plan to this computer before anyone sees it: the rights this
    /// account has, the services there are, the state of the disk and network.
    pub(super) fn fit(
        &self,
        session: &Session,
        mut plan: Plan,
    ) -> Result<(Plan, String), (String, Problem)> {
        let situation = (self.parts.situation)();
        let cwd = self.cwd(session);
        plan.folder = Some(cwd.clone());
        let mut notes = String::new();
        for (i, command) in plan.commands.iter_mut().enumerate() {
            if let Some(fitted) = right_name::fit(command, &cwd, &self.parts.home) {
                notes.push_str(&t!("installers.this_is_the_one", file = fitted.file));
                *command = fitted.command;
            }
            match preflight::prepare(command, &cwd, &situation, self.parts.world.as_ref()) {
                Ok((better, why)) => {
                    plan.raised |= preflight::raised_for_files(command, &better);
                    *command = better;
                    for note in why {
                        if !notes.contains(&note) {
                            notes.push_str(&note);
                            notes.push(' ');
                        }
                    }
                }
                Err(problem) if i == 0 => return Err((command.clone(), problem)),
                // An earlier step may well put this right.
                Err(_) => {}
            }
        }
        if plan.raised {
            // The way back was made for an ordinary account.
            plan.undo = None;
        }
        Ok((plan, notes))
    }

    /// A folder that everything else needs, which this plan would take away.
    pub(super) fn under_the_floor(&self, session: &Session, plan: &Plan) -> Option<Fallen> {
        Floor::here(&self.parts.home).under_all(&plan.commands, &self.cwd(session))
    }

    /// A command that only went to another folder.
    fn moved_to(&self, session: &Session, plan: &Plan) -> bool {
        let last = plan.commands.last().map(|c| c.trim());
        let goes = last.is_some_and(|c| c == "cd" || c.starts_with("cd ") || c.contains("&& cd "));
        goes && session.cwd.is_some()
    }

    /// The folder that commands run in, with the home folder as "~".
    pub(super) fn where_i_am(&self, session: &Session) -> PathBuf {
        let folder = self.cwd(session);
        match folder.strip_prefix(&self.parts.home) {
            Ok(rest) => Path::new("~").join(rest),
            Err(_) => folder,
        }
    }

    pub(super) fn here(&self, session: &Session) -> Here {
        Here {
            folder: self.where_i_am(session),
            home: self.parts.home.clone(),
        }
    }

    /// "Yes, and don't ask again" is written down once it was worth a yes.
    /// Returns what to say about it.
    fn dont_ask_again(&self, may: Option<BTreeSet<Allowed>>, answer: Confirmation) -> String {
        if answer != Confirmation::Always {
            return String::new();
        }
        let Some(allowed) = may else {
            // Typed where it wasn't offered.
            return t!("always.a_yes_for_once").into();
        };
        let what = in_words(&allowed);
        match self.parts.always.add(allowed) {
            Ok(()) => t!("engine.i_wont_ask_again_for_ask", what = what),
            Err(e) => t!("engine.i_couldnt_write_down_not_to", e = e),
        }
    }

    /// A "don't ask again" from an older version that allowed too much is
    /// taken back, and the user hears about it once.
    fn took_back(&self) -> Option<String> {
        let what: Vec<String> = self.parts.always.narrow().into_iter().collect();
        let words = everyday::together(&what);
        (!what.is_empty()).then(|| t!("always.taken_back", what = words))
    }

    pub(super) fn what_needs_no_question(&self) -> Reply {
        let approved = self.settings.commands.approved;
        let mut lines: Vec<String> = [
            (approved.files, "changes to files"),
            (approved.settings, "changes to settings"),
            (approved.deletes, "deleting, with a way back"),
            (approved.for_good, "what can't come back"),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, what)| (*what).to_string())
        .collect();
        lines.extend(self.parts.always.all().iter().map(|a| a.in_a_list()));
        if lines.is_empty() {
            return Reply::say(t!("engine.theres_nothing_you_told_me_to"));
        }
        Reply::say(t!("engine.these_i_run_without_asking_because"))
            .details(lines.join("\n"))
            .choice(t!("engine.ask_me_again"), "ask me again")
    }

    pub(super) fn ask_again(&mut self) -> Reply {
        let mut settings = self.settings.clone();
        settings.commands.approved = Approved::default();
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("engine.i_couldnt_change_that", e = e));
        }
        self.settings = settings;
        match self.parts.always.clear() {
            Ok(()) => Reply::say(t!("engine.good_ill_ask_again_for_all")),
            Err(e) => Reply::sorry(t!("engine.i_couldnt_change_that", e = e)),
        }
    }

    pub(super) fn run_plan(
        &mut self,
        session: &mut Session,
        plan: &Plan,
        progress: OnProgress,
    ) -> Reply {
        // It was switched off while the question stood there.
        let stops = self.without_bash_for(&plan.commands.join("\n"));
        if let Some(reply) = stops.filter(|_| plan.typed || plan.by_enter) {
            return reply;
        }
        if let Some(program) = &plan.on_a_screen {
            let folder = self.cwd(session);
            let command = plan.commands.join(" && ");
            self.ran.borrow_mut().push(command.clone());
            // Only a window of mine can be drawn on.
            let in_the_window = session.is_a_window && !session.is_from_elsewhere;
            let agreed = plan.over_the_floor;
            let mut reply =
                self.launch_in_a_terminal(program, &command, &folder, agreed, in_the_window);
            if let Some(screen) = &mut reply.screen {
                screen.typed.clone_from(&plan.line);
            }
            return reply;
        }
        // Only once it is here can be seen whether it needs a terminal.
        if let [install, line] = plan.commands.as_slice() {
            if plan.undo.is_none() && install.starts_with("sudo apt-get install -y ") {
                let mut first = plan.clone();
                first.commands.truncate(1);
                let reply = self.run_plan(session, &first, progress);
                if !reply.ok {
                    return reply;
                }
                if let Some(reply) = self.on_a_whole_screen(session, line, progress) {
                    return reply;
                }
                let mut then = plan.clone();
                then.commands.remove(0);
                return self.run_plan(session, &then, progress);
            }
        }
        // The way back is written down first. Without it, nothing happens.
        if let Some(undo) = &plan.undo {
            let about = mid_sentence(undo.done.trim_end_matches('.'));
            let written = self.write_down(about, Vec::new(), undo.commands.clone());
            if let Err((why, _)) = written {
                return Reply::sorry(t!("floor.not_without_a_way_back", why = why));
            }
        }
        let desktop_part = installers::desktop_part(plan);
        progress(Progress::Doing(match plan.typed {
            true => t!(
                "engine.running",
                command = its_beginning(&plan.commands.join("; "))
            ),
            false => plan.summary.clone(),
        }));
        // The folder that it was shown for. They may have gone on to another
        // one since, and there the same name is another file.
        let now_in = self.cwd(session);
        let folder = plan.folder.clone().unwrap_or_else(|| now_in.clone());
        let mut cwd = folder.clone();
        self.ran.borrow_mut().extend(plan.commands.iter().cloned());
        let before = match plan.undo.is_none() && !plan.for_good {
            true => match self.look_first(&plan.commands, &cwd, &plan.assess()) {
                Ok(before) => Some(before),
                Err(none) if plan.leans_on_a_copy => {
                    return self.without_a_copy(session, plan, &none.0)
                }
                Err(none) => Some(none.1),
            },
            false => None,
        };
        let comes_back = before.as_ref().is_some_and(super::safe::Before::comes_back);
        if let (true, Err(why)) = (comes_back && !plan.typed, self.parts.undo.can_write()) {
            return Reply::sorry(t!("floor.not_without_a_way_back", why = why));
        }
        let what_for = match plan.typed {
            true => t!(
                "engine.password_for",
                command = shorten(&plan.commands.join("; "), 60)
            ),
            false => t!("engine.password_to", what = mid_sentence(&plan.summary)),
        };
        // Whoever sits here may not know of it.
        let what_for = match session.is_from_elsewhere {
            true => t!("engine.password_not_from_here", what_for = what_for),
            false => what_for,
        };
        let by_hand = session.came_by_hand(plan);
        let result = one_job::by_hand(by_hand, || {
            their_shell::as_typed(plan.by_enter, || {
                one_job::what_for(&what_for, || self.run_noted(plan, &mut cwd))
            })
        });
        if plan.undo.is_some() {
            self.parts.undo.happened_now();
        }
        let after = before.map(|before| self.look_after(before));
        // A plan that didn't go anywhere leaves them where they are.
        session.cwd = Some(if cwd == folder { now_in } else { cwd });
        if desktop_part.is_some() && desktop_part != installers::desktop_part(plan) {
            self.needs_a_new_sign_in.set(true);
        }
        // What it printed is what "that" means now, and no older list.
        session.results.clear();
        let mut reply = self.report(session, plan, &result);
        if let (Some(file), true) = (result.meant.last(), result.success()) {
            reply.text.push(' ');
            reply
                .text
                .push_str(t!("installers.this_is_the_one", file = file).trim_end());
        }
        // Part of it may have happened. The way back skips what didn't.
        if plan.undo.is_some() && !result.success() {
            reply.text.push_str(t!("engine.if_part_of_it_went_through"));
        }
        if let Some(after) = after.filter(|a| !a.lost && !a.back.is_empty()) {
            let about = format!("\"{}\"", shorten(&plan.commands.join(" && "), 60));
            let noted = self.remember_change("", about, Vec::new(), after.back);
            reply.choices.extend(noted.choices);
        }
        if let Some(upkeep) = plan.sets.as_deref().filter(|_| result.success()) {
            if !self.keep_upkeep(upkeep) {
                reply.text.push_str(t!("housekeeping.but_not_saved"));
            }
        }
        if let Some(then) = plan.then.as_deref().filter(|_| result.success()) {
            let next = self.propose(session, then.clone(), progress);
            let said = [reply.text.trim(), next.text.trim()].join(" ");
            let choices = [reply.choices, next.choices.clone()].concat();
            return Reply {
                text: said.trim().to_string(),
                choices,
                ..next
            };
        }
        reply
    }

    /// There was going to be a copy, and that's why it could run. Without one
    /// nothing has happened yet, and it is theirs to say.
    fn without_a_copy(&mut self, session: &mut Session, plan: &Plan, why: &Without) -> Reply {
        let mut plan = plan.clone();
        plan.leans_on_a_copy = false;
        plan.for_good = true;
        let shown = plan.commands.join("\n");
        session.pending = Some(Pending::Plan(plan));
        without_a_copy(why).details(shown)
    }

    /// Every command came to its end. `but` is an error that one of them
    /// reported all the same, and then nobody says that all is well.
    fn it_all_ran(
        &mut self,
        session: &mut Session,
        plan: &Plan,
        result: &PlanResult,
        whole: &str,
        but: Option<&str>,
    ) -> Reply {
        let output = last_lines(whole, SHOWN_LINES);
        let with = |says: String| match but {
            Some(but) => [says.as_str(), but].join(" "),
            None => says,
        };
        if let Some(reply) = self.after_an_installer(plan) {
            return reply.details_from_the_end(whole, SHOWN_LINES);
        }
        if let Some(undo) = &plan.undo {
            return Reply::say(with(undo.done.clone())).choice(t!("engine.undo"), "undo that");
        }
        if let [command] = plan.commands.as_slice() {
            if let Some(name) = one_word_after(command, "sudo apt-get install -y ") {
                let mut reply = Reply::say(with(t!("engine.is_installed", name = name)));
                if matches!(apps::find(&(self.parts.apps)(), name), Found::One(_)) {
                    reply = reply.choice(t!("engine.open_it"), format!("open {name}"));
                }
                return reply.choice(t!("engine.uninstall_it"), format!("uninstall {name}"));
            }
            if let Some(name) = one_word_after(command, "sudo apt-get remove -y ") {
                return Reply::say(with(t!("engine.is_off_this_computer", name = name)))
                    .choice(t!("engine.install_it_again"), format!("install {name}"));
            }
        }
        let steps = result.steps.iter().map(|(c, o)| (c.as_str(), o));
        if let Some(says) = Updated::of_all(steps).map(|updated| updated.in_words()) {
            return self.after_updates(Reply::say(with(says)).details_from_the_end(whole, 6));
        }
        let changed = plan.assess().needs_confirmation();
        // "Done" alone says neither what nor where.
        let here = self.cwd(session);
        let did: Option<Vec<String>> = plan
            .commands
            .iter()
            .map(|command| said_as::did(command, &here))
            .collect();
        if let Some(did) = did.filter(|did| !did.is_empty()) {
            return Reply::say(match but {
                Some(but) => format!("{} {but}", did.join(" ")),
                None => format!("{} {}", voice::done(), did.join(" ")),
            })
            .details_from_the_end(whole, SHOWN_LINES);
        }
        if let ([command], false) = (plan.commands.as_slice(), changed) {
            if !self.moved_to(session, plan) {
                let text = match (but, output.is_empty()) {
                    (Some(but), _) => but,
                    (None, true) => voice::nothing_to_say(),
                    (None, false) => voice::here_it_is(),
                };
                let mut reply = Reply::say(text).details_from_the_end(whole, SHOWN_LINES);
                reply.aloud = match but {
                    Some(_) => None,
                    None => Some(said_as::found(command, &result.output(), &here)),
                };
                return reply;
            }
        }
        let text = match (changed, output.is_empty()) {
            _ if but.is_some() => but.unwrap_or_default(),
            // What it printed may say that it didn't work, and nobody read it.
            (true, true) => voice::done(),
            (false, true) if self.moved_to(session, plan) => {
                return Reply::say(t!(
                    "engine.youre_in_now",
                    session = paths::friendly(&self.cwd(session))
                ))
            }
            (false, true) => voice::nothing_to_say(),
            (_, false) => voice::here_it_is(),
        };
        Reply::say(text).details_from_the_end(whole, SHOWN_LINES)
    }

    fn report(&mut self, session: &mut Session, plan: &Plan, result: &PlanResult) -> Reply {
        // A terminal shows what was printed and what went wrong on the way.
        let whole = match plan.typed {
            true => result.all_that_was_said(),
            false => result.output(),
        };
        let output = last_lines(&whole, SHOWN_LINES);
        if self.cut_off.is_none() {
            let failed = result.failure();
            let failed = failed.map(|(command, o)| (command.as_str(), o.stderr.as_str()));
            if let Some(reply) = self.after_a_snapshot(plan, failed) {
                return reply;
            }
            if let Some(reply) = self.after_a_backup(plan, failed, &output) {
                return reply;
            }
        }
        if result.success() {
            let but = plan.typed.then(|| result.complaint()).flatten();
            let but = but.map(|line| t!("engine.but_it_said_an_error", line = shorten(&line, 120)));
            let reply = self.it_all_ran(session, plan, result, &whole, but.as_deref());
            return match but {
                Some(_) => reply.choice(t!("engine.explain_it"), "explain that"),
                None => reply,
            };
        }
        let Some((command, outcome)) = result.failure() else {
            return Reply::sorry(t!("engine.it_didnt_finish"));
        };
        if let Some(says) = self.cut_off.clone() {
            return Reply::sorry(says).details_from_the_end(&whole, SHOWN_LINES);
        }
        let record = Record::new(command, &self.cwd(session), outcome);
        let far = how_far(command, &outcome.trace);
        let around = far.around();
        let part = far.at.as_deref().unwrap_or(command);
        if let Some(says) = diagnose::nothing_to_stop(part, outcome.exit_code) {
            if far.after.is_empty() && result.skipped == 0 {
                return Reply::say(format!("{says}{around}"))
                    .details_from_the_end(&whole, SHOWN_LINES);
            }
        }
        if let Some(says) = diagnose::an_answer(part, outcome.exit_code, &outcome.stderr) {
            if far.after.is_empty() && result.skipped == 0 {
                return Reply::say(format!("{says}{around}"))
                    .details_from_the_end(&whole, SHOWN_LINES)
                    .choice(t!("engine.explain_it"), "explain that");
            }
        }
        let mut reply = match self.diagnose(&record) {
            _ if whole_screen::wanted_one(&format!("{}{}", outcome.stdout, outcome.stderr)) => {
                session.as_typed = Some(command.clone());
                // What came before it is done.
                let mut there = Plan::new(plan.summary.clone(), vec![part.to_string()]);
                there.typed = plan.typed;
                there.by_enter = plan.by_enter;
                there.on_a_screen = Some(t!("engine.that_program").to_string());
                return self.propose(session, there, &mut |_| {});
            }
            _ if plan.typed
                && self.has_tools()
                && !session.looked_for
                && bash_or_talk::could_be_said(command) =>
            {
                return self.straight_to_the_ai(session, command, &mut |_| {});
            }
            _ if plan.typed => match self.find_it_and_go_on(session, &record) {
                Some(reply) => return reply,
                None => match self.diagnose(&record) {
                    Some(found) => match self.put_right(session, command, &found) {
                        Some(reply) => return reply,
                        None => self.offer_fix(session, found),
                    },
                    None => Reply::sorry(diagnose::plain_facts_of(&record, part))
                        .choice(t!("engine.explain_it"), "what went wrong"),
                },
            },
            Some(found) => match self.put_right(session, command, &found) {
                Some(reply) => return reply,
                None => self.offer_fix(session, found),
            },
            None => Reply::sorry(diagnose::plain_facts_of(&record, part))
                .choice(t!("engine.explain_it"), "what went wrong"),
        };
        // An exit code and the last line of an error are nothing to listen to.
        if reply
            .choices
            .last()
            .is_some_and(|c| c.say == "what went wrong")
        {
            reply.aloud = Some(t!("said_as.didnt_work").into());
        }
        reply.text.push_str(&around);
        if result.skipped > 0 {
            reply
                .text
                .push_str(t!("engine.i_stopped_there_and_didnt_run"));
        }
        let errors = without_noise(outcome.stderr.trim());
        let shown = match errors.trim() {
            "" => whole.as_str(),
            errors => errors,
        };
        reply.details_from_the_end(shown, SHOWN_LINES)
    }

    /// Some updates only count after a restart, and Ubuntu notes which.
    pub(super) fn after_updates(&mut self, mut reply: Reply) -> Reply {
        let note = self.run_quietly("stat -c %n /var/run/reboot-required");
        if note.success() && !note.stdout.trim().is_empty() {
            reply.text.push_str(t!("engine.part_of_it_waits_for_a"));
            reply = reply.choice(t!("engine.restart_now"), "restart the computer");
        }
        // Another job, and theirs to start, unless it's done while they're away.
        if self.settings.paco.clean_up == Housekeeping::AskFirst {
            let left = self.left_over().ok().filter(|left| !left.names.is_empty());
            if let Some(left) = left {
                let what = left.count_in_words();
                reply = reply.choice(t!("upkeep.clean_up_after", what = what), "clean up");
            }
        }
        reply
    }

    // -- explaining -------------------------------------------------------

    pub(super) fn diagnose(&self, record: &Record) -> Option<Diagnosis> {
        diagnose::diagnose(
            record,
            &diagnose::programs(),
            &(self.parts.situation)(),
            self.parts.runner.as_ref(),
        )
    }

    /// A line written like a command, for a program that isn't here. Nothing
    /// runs, because the rest of the line might.
    pub(super) fn no_such_program(
        &mut self,
        session: &mut Session,
        line: &str,
        name: &str,
    ) -> Reply {
        let outcome = Outcome {
            exit_code: Some(127),
            stderr: format!("bash: line 1: {name}: command not found"),
            ..Outcome::default()
        };
        let record = Record::new(line.trim(), &self.cwd(session), &outcome);
        let found = self.diagnose(&record).unwrap_or_else(|| {
            Diagnosis::unfixed(t!("engine.theres_no_program_called_on_this", name = name))
        });
        if let Some(reply) = self.put_right(session, line, &found) {
            return reply;
        }
        let mut reply = self.offer_fix(session, found);
        reply.choices.retain(|choice| choice.say != "explain that");
        reply
    }

    /// Say what a failure means and, when there is a remedy, ask to run it.
    pub(super) fn offer_fix(&mut self, session: &mut Session, found: Diagnosis) -> Reply {
        match found.fix {
            Some(plan) if !plan.assess().is_forbidden() => {
                let (plan, notes) = match self.fit(session, plan) {
                    Ok(fitted) => fitted,
                    // The remedy wouldn't work here either.
                    Err((_, problem)) => {
                        return Reply::sorry(format!("{} {}", found.meaning, problem.meaning))
                            .choice(t!("engine.explain_more"), "explain that")
                    }
                };
                let shown = plan.commands.join(" && ");
                let about = (plan.assess().risk >= Risk::Modify)
                    .then(|| removing::in_full(&plan.commands, &self.cwd(session)))
                    .flatten()
                    .map_or(String::new(), |what| {
                        t!("engine.this_is_about", what = what)
                    });
                let text = t!(
                    "engine.want_me_to_run",
                    meaning = found.meaning,
                    notes = notes,
                    shown = shown,
                    about = about
                );
                session.pending = Some(Pending::Plan(plan.clone()));
                Reply {
                    ok: false,
                    ..ask_permission(text, &plan, &self.here(session))
                }
                .choice(t!("engine.explain_more"), "explain that")
            }
            _ => Reply::sorry(found.meaning).choice(t!("engine.explain_more"), "explain that"),
        }
    }

    /// The failure someone means by "that": the last command if it failed,
    /// otherwise the last one that did.
    fn last_failure(&mut self) -> Option<Record> {
        let record = self.parts.journal.last_failure()?;
        // A command from a plain terminal comes with its exit code but not its
        // output. Looking again is safe when the command only looks or builds.
        let silent = record.stdout_tail.is_empty() && record.stderr_tail.is_empty();
        if silent && record.exit_code != Some(127) {
            let rating = safety::assess(&record.command);
            if rating.risk <= Risk::Build && !rating.sudo {
                let cwd = PathBuf::from(&record.cwd);
                let again = self
                    .parts
                    .runner
                    .run(&record.command, &cwd, Duration::from_secs(120));
                if !again.success() {
                    return Some(Record::new(&record.command, &cwd, &again));
                }
            }
        }
        Some(record)
    }

    pub(super) fn explain_failure(
        &mut self,
        session: &mut Session,
        in_depth: bool,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing(
            t!("engine.looking_at_what_happened").into(),
        ));
        if !in_depth {
            if let Some(reply) = self.why_from_a_newer_output(session, progress) {
                return reply;
            }
        }
        let Some(record) = self.last_failure() else {
            let reply = Reply::say(voice::nothing_failed());
            if let Some(reply) = self.why_about_something_else(None) {
                return reply;
            }
            return match self.may_ask_for_the_terminal() {
                true => self.ask_for_the_terminal(session, reply),
                false => reply,
            };
        };
        if let Some(reply) = self.why_about_something_else(Some(&record)) {
            return reply;
        }
        let evidence = self.failure_evidence(&record);
        let origins: Vec<String> = evidence.iter().map(|e| e.origin.clone()).collect();
        session.results = evidence.clone();
        if in_depth {
            if let Some(found) = self.diagnose(&record) {
                return self.why_it_is_so(session, &record, found, evidence, progress);
            }
        }
        if !in_depth {
            if let Some(mut found) = self.diagnose(&record) {
                // What stands on the screen already is no answer to "why?".
                let last = self.last_answer.as_ref();
                let again = last.is_some_and(|(text, _)| text.starts_with(&found.meaning));
                if again && found.fix.is_none() {
                    if let Some(more) = self.more_than_that(&record) {
                        return Reply::say(more).evidence(origins);
                    }
                } else if let Some(why) = self.what_may_be_why(&record) {
                    found.meaning = format!("{} {why}", found.meaning);
                }
                found.meaning.insert_str(0, &self.which_failure(&record));
                return self
                    .offer_fix(session, found)
                    .details_from_the_end(record.stderr_tail.trim(), 12)
                    .evidence(origins);
            }
        }
        let ask = t!("engine.this_command_failed_say_what_went");
        let question = explain::question(ask, &evidence, &self.persona());
        match self.brain.ask_once(&question, false, &mut |t| {
            progress(Progress::Text(t.to_string()))
        }) {
            Ok(answer) => Reply {
                source: answer.source,
                took_ms: answer.took_ms,
                ..Reply::say(explain::without_idle_advice(&answer.text, &evidence))
            }
            .evidence(origins)
            .choice(t!("engine.fix_it"), "fix it"),
            Err(NoAnswer::NeedsConsent(items)) => self.ask_to_send(session, question, items),
            // The evidence itself, plainly labelled as nobody's opinion.
            Err(NoAnswer::Unavailable(why)) => {
                Reply::sorry(format!("{} {why}", diagnose::plain_facts(&record)))
                    .details_from_the_end(record.stderr_tail.trim(), 12)
                    .evidence(origins)
            }
        }
    }

    /// "Explain more", when what happened is known. That stands. What may be
    /// added is why this computer works that way, first from what can be seen
    /// here, and else from a model that gets the finding as settled.
    fn why_it_is_so(
        &mut self,
        session: &mut Session,
        record: &Record,
        mut found: Diagnosis,
        evidence: Vec<Evidence>,
        progress: OnProgress,
    ) -> Reply {
        let origins: Vec<String> = evidence.iter().map(|e| e.origin.clone()).collect();
        let settled = found.meaning.clone();
        let (mut source, mut took_ms) = (Source::BuiltIn, 0);
        let more = self.more_than_that(record).or_else(|| {
            let ask = format!(
                "What happened is settled and they have read it: \"{settled}\" Take it as true: \
                 don't repeat it, doubt it or correct it, and give no command. Say in one or two \
                 short sentences why a computer works that way."
            );
            let question = explain::question(&ask, &evidence, &self.persona());
            let answer = self
                .brain
                .ask_once(&question, false, &mut |t| {
                    progress(Progress::Text(t.to_string()))
                })
                .ok()?;
            (source, took_ms) = (answer.source, answer.took_ms);
            explain::only_the_why(&answer.text)
        });
        // The remedy stays on the table.
        found.meaning = match more {
            Some(more) => more,
            None => t!("engine.theres_no_more_to_it", settled = settled),
        };
        let mut reply = self.offer_fix(session, found);
        reply.choices.retain(|choice| choice.say != "explain that");
        Reply {
            source,
            took_ms,
            ..reply
        }
        .details_from_the_end(record.stderr_tail.trim(), 12)
        .evidence(origins)
    }

    /// The command itself, and the code its error points at.
    fn failure_evidence(&self, record: &Record) -> Vec<Evidence> {
        let mut evidence = vec![
            Evidence::command(record),
            Evidence::public("this computer", (self.parts.situation)().for_model()),
        ];
        evidence.extend(self.files_as_they_are(record));
        evidence.extend(self.what_ran_before(record.time_utc_ms, Some(record)));
        for (file, line) in diagnose::code_places(record).into_iter().take(2) {
            if let Some(text) = readable(&file) {
                evidence.push(Evidence::new(
                    t!("engine.line", file = paths::friendly(&file), line = line),
                    explain::lines_around(&text, line, 6),
                ));
            }
        }
        evidence
    }

    fn fix_failure(&mut self, session: &mut Session, progress: OnProgress) -> Reply {
        progress(Progress::Doing(t!("engine.working_out_a_fix").into()));
        let Some(record) = self.last_failure() else {
            return Reply::say(t!("engine.nothing_has_failed_that_i_know"));
        };
        if let Some(found) = self.diagnose(&record) {
            if found.fix.is_some() {
                return self.offer_fix(session, found);
            }
        }
        let evidence = self.failure_evidence(&record);
        let mut question = explain::question(
            "This command failed. Give one corrected Bash command that does what the user \
             wanted, or an empty command if a command can't fix it. Say why in one sentence.",
            &evidence,
            &self.persona(),
        );
        question.schema = Some(json!({
            "type": "object",
            "properties": {
                "why": { "type": "string" },
                "command": { "type": "string" }
            },
            "required": ["why", "command"]
        }));
        let mut answer = self.brain.ask(&question, false, &mut |_| {});
        // What can't work here goes back once, with the reason.
        if let Ok(first) = &answer {
            let command = super::brain::json_in(&first.text)["command"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_string();
            if let Some(wrong) = self.wont_work(session, &command) {
                question
                    .messages
                    .push(LlmChatMessage::new("assistant", first.text.clone()));
                question.messages.push(LlmChatMessage::new(
                    "user",
                    format!(
                        "That won't work here: {wrong} Give the fix that does.",
                        wrong = wrong
                    ),
                ));
                answer = self.brain.ask(&question, false, &mut |_| {});
            }
        }
        match answer {
            Ok(answer) => {
                let parsed: serde_json::Value = super::brain::json_in(&answer.text);
                let why = parsed["why"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let command = parsed["command"].as_str().unwrap_or_default().trim();
                let mut reply = if command.is_empty() {
                    Reply::sorry(if why.is_empty() {
                        t!("engine.i_couldnt_work_out_a_fix").to_string()
                    } else {
                        why
                    })
                } else {
                    // A model wrote it, so it is shown first even if harmless.
                    let mut plan = Plan::new(why.clone(), vec![command.to_string()]);
                    plan.by_a_model = true;
                    let (plan, notes) = match self.fit(session, plan) {
                        Ok(fitted) => fitted,
                        Err((command, problem)) => {
                            return Reply::sorry(format!("{why} {}", problem.meaning))
                                .details(command)
                        }
                    };
                    let command = plan.commands.join("\n");
                    // The same limits as for all that a model wants to run.
                    if let Some(no) = self.kept_out(session, &plan) {
                        return no.details(command);
                    }
                    if let Some(fallen) = self.under_the_floor(session, &plan) {
                        return Reply::sorry(fallen.why()).details(command);
                    }
                    if self.reaches_the_copies(session, &plan) {
                        return Reply::sorry(t!("safe.never_the_copies")).details(command);
                    }
                    if plan.assess().is_forbidden() {
                        return Reply::sorry(t!("engine.the_fix_the_model_came_up"))
                            .details(command);
                    }
                    let reply = Reply::ask(
                        t!("engine.want_me_to_try_this", why = why, notes = notes),
                        "yes",
                    )
                    .details(command);
                    session.pending = Some(Pending::Plan(plan));
                    reply
                };
                reply.source = answer.source;
                reply.took_ms = answer.took_ms;
                reply
            }
            Err(NoAnswer::NeedsConsent(items)) => self.ask_to_send(session, question, items),
            Err(NoAnswer::Unavailable(why)) => {
                Reply::sorry(t!("engine.i_dont_know_a_fix_for", why = why))
            }
        }
    }

    fn describe_command(
        &mut self,
        session: &mut Session,
        command: &str,
        progress: OnProgress,
    ) -> Reply {
        let verdict = teach::verdict(command);
        if let Some(steps) = teach::describe(command) {
            return Reply::say(format!("{steps}\n{verdict}"))
                .choice(t!("engine.run_it"), format!("$ {command}"));
        }
        let evidence = vec![Evidence::new("the command you typed", command)];
        let mut reply = self.explain_evidence(
            session,
            t!("engine.say_what_this_command_does"),
            evidence,
            progress,
        );
        if !reply.asks {
            reply.text = format!("{} {verdict}", reply.text);
        }
        reply
    }

    fn explain(&mut self, session: &mut Session, what: What, progress: OnProgress) -> Reply {
        let evidence = match what {
            What::Result(n) => match n.checked_sub(1).and_then(|i| session.results.get(i)) {
                Some(item) => vec![item.clone()],
                None if session.results.is_empty() => {
                    return Reply::sorry(t!("engine.theres_no_list_to_pick_from"))
                }
                None => {
                    return Reply::sorry(t!(
                        "engine.the_list_goes_from_1_to",
                        results = session.results.len()
                    ))
                }
            },
            What::Terminal => match self.terminal_evidence() {
                found if found.is_empty() => {
                    if self.may_ask_for_the_terminal() {
                        let reply = Reply::say(t!("engine.im_not_looking_at_your_terminals"));
                        return self.ask_for_the_terminal(session, reply);
                    }
                    return Reply::say(if self.sees_the_terminal() {
                        t!("engine.i_havent_seen_anything_there_yet")
                    } else {
                        t!("engine.im_not_looking_at_your_terminals_2")
                    });
                }
                found => found,
            },
            // The newest thing that happened, whether it went well or not. An
            // older failure is not what "that" is about.
            What::Last if session.results.first().is_none_or(Evidence::is_a_command) => {
                match self.commands_that_ran().last() {
                    Some(record) if !record.failed() && !record.stdout_tail.trim().is_empty() => {
                        vec![Evidence::command(record)]
                    }
                    Some(record) if !record.failed() => {
                        return Reply::say(t!(
                            "engine.went_well_and_printed_nothing_so",
                            command = shorten(&record.command, 60)
                        ))
                    }
                    _ => return self.explain_failure(session, true, progress),
                }
            }
            What::Last => session.results.iter().take(3).cloned().collect(),
            What::File(name) => match self.file_as_evidence(session, &name) {
                Ok(item) => vec![item],
                Err(reply) => return *reply,
            },
        };
        session.results = evidence.clone();
        if let [one] = evidence.as_slice() {
            let text = one
                .text
                .split_once("--- output ---\n")
                .map_or(one.text.as_str(), |t| t.1);
            if let Some(reply) = self.about_a_log(session, text) {
                return reply.evidence(vec![one.origin.clone()]);
            }
        }
        // A letter or a recipe is no log.
        if evidence
            .iter()
            .all(|one| documents::is_a_paper(&one.origin))
        {
            return self.read_documents(session, t!("engine.explain_this"), evidence, progress);
        }
        // What a log complains about may have been done by a command.
        let mut evidence = evidence;
        let went_wrong = match evidence.as_slice() {
            [one] if !one.text.starts_with("$ ") => around::when_it_went_wrong(&one.text),
            _ => None,
        };
        evidence.extend(went_wrong.and_then(|at| self.what_ran_before(at, None)));
        self.explain_evidence(session, t!("engine.explain_this"), evidence, progress)
    }

    /// Whether something is wrong, from the lines of a log.
    fn about_a_log(&mut self, session: &mut Session, text: &str) -> Option<Reply> {
        let now = said_at::now();
        let commands = self.commands_that_ran();
        let entries =
            logs::read(text, now).or_else(|| Some(vec![logs::known_line(text, &commands)?]))?;
        let counts_to_24 = self.counts_to_24;
        let verdict = logs::verdict(&entries, &commands, &|at| {
            said_at::beside(at.timestamp(), now, counts_to_24)
        });
        self.verdict = Some(verdict.text.clone());
        let mut reply = Reply {
            anyones: true,
            ..Reply::say(verdict.text)
        };
        if let [first, ..] = verdict.unknown.as_slice() {
            session.results = verdict
                .unknown
                .iter()
                .map(|line| Evidence::new("a line of the log", line.clone()))
                .collect();
            reply = reply
                .details(verdict.unknown.join("\n"))
                .choice(t!("engine.take_a_guess_at_it"), "explain 1");
            debug_assert!(!first.is_empty());
        }
        Some(reply)
    }

    /// Ask a model about evidence, or show the evidence when there is none.
    pub(super) fn explain_evidence(
        &mut self,
        session: &mut Session,
        ask: &str,
        evidence: Vec<Evidence>,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing("Reading".into()));
        let origins: Vec<String> = evidence.iter().map(|e| e.origin.clone()).collect();
        let question = explain::question(ask, &evidence, &self.persona());
        match self.brain.ask_once(&question, false, &mut |t| {
            progress(Progress::Text(t.to_string()))
        }) {
            Ok(answer) => Reply {
                source: answer.source,
                took_ms: answer.took_ms,
                ..Reply::say(explain::without_idle_advice(&answer.text, &evidence))
            }
            .evidence(origins),
            Err(NoAnswer::NeedsConsent(items)) => self.ask_to_send(session, question, items),
            Err(NoAnswer::Unavailable(why)) => {
                let shown: Vec<String> = evidence
                    .iter()
                    .map(|e| format!("{}\n{}", e.origin, last_or_first(&e.text, 14)))
                    .collect();
                Reply::sorry(t!("engine.heres_what_i_found_as_it", why = why))
                    .details(shown.join("\n\n"))
                    .evidence(origins)
            }
        }
    }

    /// The file with this name, right here or somewhere under home.
    pub(super) fn path_of(&self, session: &Session, name: &str) -> Option<PathBuf> {
        let direct = self.cwd(session).join(paths::expand_home(name));
        if direct.is_file() {
            return Some(direct);
        }
        let query = Query {
            words: name.split_whitespace().map(str::to_string).collect(),
            ..Query::default()
        };
        self.files_in(&self.parts.home, &query, 5)
            .into_iter()
            .find(|hit| !hit.is_folder)
            .map(|hit| hit.path)
    }

    fn file_as_evidence(&self, session: &Session, name: &str) -> Result<Evidence, Box<Reply>> {
        let Some(path) = self.path_of(session, name) else {
            return Err(Box::new(Reply::missed(t!(
                "engine.i_cant_find",
                name = name
            ))));
        };
        let shown = paths::friendly(&path);
        match self.words_in(&path) {
            Some(text) => Ok(Evidence::new(shown, text)),
            None if self.is_empty(&path) => Err(Box::new(Reply::say(t!("dropped.its_empty")))),
            None => Err(Box::new(Reply::sorry(t!(
                "engine.isnt_something_i_can_read_its",
                shown = shown
            )))),
        }
    }

    /// The paper that a question describes, when there is one. Of several the
    /// one changed last, and the answer says which it is.
    pub(super) fn a_paper_they_mean(&self, text: &str) -> Option<Evidence> {
        documents::described(text).into_iter().find_map(|words| {
            let query = Query {
                words,
                ..Query::default()
            };
            let paper = |hit: &find::Hit| {
                let name = hit.path.file_name().map(|n| n.to_string_lossy());
                !hit.is_folder && name.is_some_and(|n| documents::is_a_paper(&n))
            };
            let hit = self
                .files_in(&self.parts.home, &query, 5)
                .into_iter()
                .find(paper)?;
            let words = self.words_in(&hit.path)?;
            Some(Evidence::new(paths::friendly(&hit.path), words))
        })
    }

    pub(super) fn ask_to_send(
        &mut self,
        session: &mut Session,
        question: Question,
        items: Vec<Personal>,
    ) -> Reply {
        let list: Vec<String> = items.into_iter().map(|p| p.0).collect();
        let host = self
            .brain
            .cloud
            .as_ref()
            .map_or_else(String::new, |c| c.host().to_string());
        let preview: Vec<String> = question
            .out
            .as_ref()
            .unwrap_or(&question.messages)
            .iter()
            .skip(1)
            .map(|m| m.content.clone())
            .collect();
        session.pending = Some(Pending::Send {
            question,
            private: true,
        });
        let mut says = t!(
            "engine.to_answer_that_id_send_to",
            list = list.join(" and "),
            host = host
        );
        if self.brain.why_not_here.is_some() {
            says = [t!("work.the_one_here_is_silent"), &says].join(" ");
        }
        if self.brain.could_do_it_here() && !self.brain.private {
            says = [&says, t!("work.or_the_one_here")].join(" ");
        }
        Reply::ask(says, "yes").details(crate::core::exec::journal::redact(&preview.join("\n\n")))
    }

    // -- the computer -----------------------------------------------------

    pub(super) fn cwd(&self, session: &Session) -> PathBuf {
        session
            .cwd
            .clone()
            .unwrap_or_else(|| self.parts.home.clone())
    }

    pub(super) fn run_quietly(&self, command: &str) -> crate::core::exec::runner::Outcome {
        self.ran.borrow_mut().push(windows::in_short(command));
        self.look_up(command)
    }

    /// The same for what TalkOS checks for itself. Nobody asked for that, so
    /// it isn't shown.
    pub(super) fn look_up(&self, command: &str) -> crate::core::exec::runner::Outcome {
        if let Some(known) = self.known.borrow().get(command) {
            return known.clone();
        }
        let run = || {
            self.parts
                .runner
                .run(command, &self.parts.home, PROBE_TIMEOUT)
        };
        runner::without_showing(|| lock::as_one_of(whose_look(command), run))
    }

    /// Starts with a program that is installed, and says what to do with it.
    /// "Firefox in the dark" is Firefox, and something else.
    fn app_in(&self, said: &str, installed: &[apps::App]) -> Option<(String, String)> {
        let words: Vec<&str> = said.split_whitespace().collect();
        (1..words.len()).rev().find_map(|n| {
            let name = words[..n].join(" ");
            apps::only_a_name(&name, installed).map(|_| {
                let extra = words[n..].join(" ");
                match apps::find(installed, &name) {
                    Found::One(app) => (app.name, extra),
                    _ => (name, extra),
                }
            })
        })
    }

    fn is_a_command(&self, said: &str) -> bool {
        let mut words = said.split_whitespace();
        let program = words.next().unwrap_or_default();
        words.next().is_some() && diagnose::programs().contains(program)
    }

    fn open(&mut self, session: &mut Session, target: &str, progress: OnProgress) -> Reply {
        let said = target.trim();
        // A model writes "google in firefox".
        let whole = format!("open {said}");
        if let Some(parts) = open_parts::read(&whole, &(self.parts.apps)()) {
            if let Some(reply) = self.open_in_parts(&parts) {
                return reply;
            }
        }
        if let Some(to) = browser::understand(&whole) {
            return self.browse(&to);
        }
        let lower = said.to_lowercase();
        let place = lower
            .trim_start_matches("my ")
            .trim_start_matches("the ")
            .trim_end_matches(" folder")
            .trim_end_matches(" directory")
            .to_string();

        if let Some(url) = browser::address(said) {
            return self.launch_target(&url, &url);
        }
        let lesson = self.learned.app_for(&place).map(str::to_string);
        if let Some(folder) = self.known_folder(&place).filter(|_| lesson.is_none()) {
            let name = match folder == self.parts.home {
                true => "home",
                false => place.as_str(),
            };
            return self.launch_target(&format!("your {name} folder"), &folder.to_string_lossy());
        }
        let direct = self.parts.home.join(paths::expand_home(said));
        if (said.contains('/') || said.contains('.')) && direct.exists() {
            return self.launch_target(said, &direct.to_string_lossy());
        }
        // A folder by its name, and a path that isn't there as it was written.
        let is_a_folder = lower.ends_with(" folder") || lower.ends_with(" directory");
        if is_a_folder || said.contains('/') {
            let said = match is_a_folder && !said.contains('/') {
                true => [place.as_str(), "/"].concat(),
                false => meant::without_kind(said).0.to_string(),
            };
            if let Some(reply) = self.open_by_its_real_name(&said) {
                return reply;
            }
        }

        let installed = (self.parts.apps)();
        let wanted = lesson.as_deref().unwrap_or(said);
        let found = match apps::find(&installed, wanted) {
            // With a slip of the fingers in it.
            Found::Nothing => apps::kind_of(wanted)
                .map_or(Found::Nothing, |(word, _)| apps::find(&installed, word)),
            // Which terminal is the usual one is a setting of the system.
            Found::One(app) if app.categories.iter().any(|c| c == "TerminalEmulator") => {
                let is_general = apps::kind_of(wanted).is_some();
                let id = self.look_up("xdg-terminal-exec --print-id").stdout;
                let id = id.trim().trim_end_matches(".desktop");
                let usual = installed.iter().find(|a| is_general && a.id == id);
                Found::One(usual.cloned().unwrap_or(app))
            }
            found => found,
        };
        match found {
            Found::One(app) => return self.launch_app(&app),
            Found::Several(options) => {
                let mut reply = Reply::say(t!("engine.which_one"));
                for app in options.into_iter().take(6) {
                    let say = format!("open {}", app.name);
                    reply = reply.choice(app.name, say);
                }
                return reply;
            }
            Found::Nothing => {}
        }
        if let Some((name, url)) = browser::well_known(&place) {
            return self.launch_target(name, url);
        }

        let page = place
            .trim_end_matches(" settings")
            .trim_end_matches(" preferences");
        if let Some(panel) = self.page_called(page).filter(|_| page != place) {
            return self.launch(&t!("engine.settings", page = panel.name), &panel.command);
        }
        if page != place || crate::core::desktop::gnome::settings_page(page).is_some() {
            if let Some(command) = self.parts.desktop.settings_command(Some(page)) {
                return self.launch(&t!("engine.settings", page = page), &command);
            }
        }

        // Not an application: maybe a file or folder with that name.
        let wanted = self.wanted_file(said);
        let folder = wanted.place().is_none() && lower.ends_with(" folder");
        let FoundFiles { hits, sure } = match folder {
            true => {
                let query = Query {
                    words: place.split_whitespace().map(str::to_string).collect(),
                    kind: Some(Kind::Folder),
                    ..Query::default()
                };
                let hits = self.files_in(&self.parts.home, &query, 5);
                FoundFiles { hits, sure: false }
            }
            false => self.find_the_file(&wanted),
        };
        match hits.as_slice() {
            // "run python3 report.py"
            [] if self.is_a_command(said) && looks_typed(said) => {
                self.propose_command(session, said, progress)
            }
            // "firefox in the dark": the words that are left over would go to
            // it as addresses.
            [] if self.app_in(said, &installed).is_some() => {
                let (app, extra) = self.app_in(said, &installed).unwrap_or_default();
                Reply {
                    // A model may know what the rest of it means.
                    missed: true,
                    ..Reply::ask_back(t!("engine.i_can_open_but_i_dont", app = app, extra = extra))
                }
                .choice(t!("engine.just_open", app = app), format!("open {app}"))
            }
            [] => {
                if let Some(reply) = self.open_by_its_real_name(said) {
                    return reply;
                }
                match (self.not_there(&wanted), apps::package_for(&lower)) {
                    (Some(reply), _) => reply,
                    (_, Some(package)) => {
                        Reply::sorry(t!("engine.theres_no_here_yet", said = said))
                            .choice(t!("engine.install_one"), format!("install {package}"))
                    }
                    (_, None) => Reply::missed(t!("engine.i_cant_find_an_app_or", said = said)),
                }
            }
            [only] => self.open_hit(only),
            [first, rest @ ..] if sure => {
                let reply = self.open_hit(first);
                match rest {
                    [other] => {
                        let path = paths::friendly(&other.path);
                        reply.choice(t!("the_file.not_that_one"), format!("open {path}"))
                    }
                    _ => {
                        let others = format!("find files called {}", wanted.name());
                        reply.choice(t!("the_file.not_that_one"), others)
                    }
                }
            }
            several => {
                let mut reply = Reply::say(t!("engine.i_found_a_few_which_one"));
                for hit in several {
                    let path = paths::friendly(&hit.path);
                    reply = reply.choice(path.clone(), format!("open {path}"));
                }
                reply
            }
        }
    }

    /// Opens what has this name, however it is written. None when nothing has.
    fn open_by_its_real_name(&mut self, said: &str) -> Option<Reply> {
        match self.really_called(said, &self.parts.home) {
            Real::One(path) => {
                let name = paths::friendly(&path);
                Some(self.launch_target(&name, &path.to_string_lossy()))
            }
            Real::Several(all) => {
                let ask = Reply::say(t!("engine.i_found_a_few_which_one"));
                let all = real_names::in_words(&all).into_iter().take(5);
                Some(all.fold(ask, |ask, path| {
                    let say = format!("open {path}");
                    ask.choice(path, say)
                }))
            }
            Real::Nowhere => None,
        }
    }

    /// A page of Ubuntu's Settings that has no short name of its own, by the
    /// name that stands on it.
    fn page_called(&self, page: &str) -> Option<panels::Panel> {
        let all = (self.parts.panels)();
        let own = all.iter().find(|one| one.name.eq_ignore_ascii_case(page));
        match crate::core::desktop::gnome::settings_page(page) {
            _ if own.is_some() => own.cloned(),
            Some(_) => None,
            None => panels::best(&all, page),
        }
    }

    /// "Network settings" are there, on whatever page they stand.
    pub(super) fn has_settings_for(&self, name: &str) -> bool {
        let low = name.trim_start_matches("the ").to_lowercase();
        let page = low.strip_suffix(" settings");
        page.is_some_and(|page| {
            crate::core::desktop::gnome::settings_page(page).is_some()
                || self.page_called(page).is_some()
        })
    }

    fn open_hit(&mut self, hit: &Hit) -> Reply {
        let name = hit
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.launch_target(&name, &hit.path.to_string_lossy())
    }

    /// Ubuntu has two places for software. What isn't in the first may be in
    /// the second, like Spotify.
    fn where_it_is(&mut self, command: String) -> String {
        let Some(name) = command.strip_prefix("sudo apt-get install -y ") else {
            return command;
        };
        let known = self.look_up(&format!("apt-cache show --no-all-versions {name}"));
        if known.success() {
            return command;
        }
        let snap = self.look_up(&format!("snap info {name}"));
        let stable = snap
            .stdout
            .lines()
            .map(str::trim)
            .find(|line| line.starts_with("latest/stable:"));
        match stable {
            Some(line) if snap.success() && !line.ends_with('\u{2013}') => {
                // Some say of themselves that they need the run of the system.
                let whole = if line.ends_with("classic") {
                    " --classic"
                } else {
                    ""
                };
                format!("sudo snap install {name}{whole}")
            }
            _ => command,
        }
    }

    /// The level as it really is. Whoever wants it louder wants to hear it, so
    /// the sound comes on with it. Quieter leaves it off, and says so.
    fn how_loud_it_is_now(&mut self, level: &Level) -> Reply {
        let look = || self.look_up("wpctl get-volume @DEFAULT_AUDIO_SINK@").stdout;
        let mut read = look();
        let wants_to_hear = !matches!(level, Level::Down | Level::Set(0));
        let mut came_on = false;
        if read.contains("[MUTED]") && wants_to_hear {
            let on = self
                .parts
                .desktop
                .system_command(&SystemAction::Mute(false));
            came_on = on.is_some_and(|on| self.run_quietly(&on).success());
            read = look();
        }
        let share = read.split_whitespace().find_map(|w| w.parse::<f64>().ok());
        let Some(share) = share else {
            return Reply::say(done(&SystemAction::Volume(*level)));
        };
        let percent = (share * 100.0).round();
        if read.contains("[MUTED]") {
            return Reply::say(t!("engine.volume_is_at_and_off", percent = percent))
                .choice(t!("set_now.turn_it_on"), "unmute");
        }
        Reply::say(match came_on {
            true => t!("engine.volume_is_at_and_on_again", percent = percent),
            false => t!("engine.volume_is_at", percent = percent),
        })
    }

    fn switch(&mut self, action: &SystemAction) -> Reply {
        if self.parts.desktop.has_preferences() {
            let named = |setting: &str, on: bool| Ask {
                setting: setting.to_string(),
                to: if on { To::On } else { To::Off },
            };
            match action {
                SystemAction::DarkMode(dark) => return self.dark(*dark),
                SystemAction::NightLight(on) => {
                    return self.change_setting(&named("night light", *on))
                }
                SystemAction::DoNotDisturb(on) => {
                    return self.change_setting(&named("do not disturb", *on))
                }
                _ => {}
            }
        }
        let Some(command) = self.parts.desktop.system_command(action) else {
            return Reply::sorry(t!(
                "engine.i_dont_have_a_way_to",
                name = self.parts.desktop.name()
            ));
        };
        let outcome = self.run_quietly(&command);
        let record = Record::new(&command, &self.parts.home, &outcome);
        self.parts.journal.append(&record);
        if let (true, SystemAction::Volume(level)) = (outcome.success(), action) {
            return self.how_loud_it_is_now(level);
        }
        if outcome.success() {
            // Heard by nobody, it may be what they didn't mean.
            let back = match action {
                SystemAction::Mute(on) => Some(SystemAction::Mute(!on)),
                SystemAction::Wifi(on) => Some(SystemAction::Wifi(!on)),
                SystemAction::Bluetooth(on) => Some(SystemAction::Bluetooth(!on)),
                _ => None,
            };
            let back = back.and_then(|back| self.parts.desktop.system_command(&back));
            if let Some(back) = back {
                let says = done(action);
                let about = t!("engine.the_sound_or_a_connection").into();
                return self.remember_change(&says, about, Vec::new(), vec![back]);
            }
            let reply = Reply::say(done(action));
            return if *action == SystemAction::Screenshot {
                reply.stepping_aside()
            } else {
                reply
            };
        }
        let missing = match action {
            SystemAction::Volume(_) | SystemAction::Mute(_) => {
                t!("engine.i_cant_find_any_speakers_on")
            }
            SystemAction::Brightness(_) => t!("engine.this_screen_doesnt_let_me_change"),
            SystemAction::Wifi(_) => t!("engine.i_couldnt_switch_the_wi_fi"),
            SystemAction::Bluetooth(_) => {
                t!("engine.i_couldnt_switch_bluetooth_this_computer")
            }
            SystemAction::Playing(_)
            | SystemAction::PlayPause
            | SystemAction::NextTrack
            | SystemAction::PreviousTrack => t!("engine.nothing_is_playing_that_i_can"),
            _ => t!("engine.that_didnt_work"),
        };
        Reply::sorry(missing).choice(t!("engine.what_went_wrong_2"), "what went wrong")
    }

    // -- setups ------------------------------------------------------------

    pub(super) fn setup(&mut self, session: &mut Session, name: &str, wish: Wish) -> Reply {
        if matches!(wish, Wish::Is(_) | Wish::Add(_)) {
            let ask = self.ask_to_write(session, || Later::Setup(name.into(), wish.clone()));
            if let Some(ask) = ask {
                return ask;
            }
        }
        let mut all = self.parts.setups.all();
        let known = all.contains_key(name);
        let mut missing = Vec::new();
        let said = match wish {
            Wish::Open { .. } => {
                return match all.get(name) {
                    Some(items) => self.open_setup(name, &items.clone()),
                    None => {
                        session.pending = Some(Pending::Setup(name.to_string()));
                        Reply::ask_back(t!("engine.i_dont_know_what_you_need", name = name))
                    }
                }
            }
            Wish::Show => {
                return match all.get(name) {
                    Some(items) => Reply::say(t!("engine.for", name = name, items = names(items)))
                        .choice(t!("engine.open_them"), format!("open my {name} apps")),
                    None => Reply::say(t!("engine.i_dont_have_a_setup", name = name)),
                }
            }
            Wish::Forget => {
                if all.remove(name).is_none() {
                    return Reply::say(t!("engine.i_dont_have_a_setup", name = name));
                }
                t!("engine.i_forgot_your_setup", name = name)
            }
            Wish::Remove(things) => {
                let Some(items) = all.get_mut(name) else {
                    return Reply::say(t!("engine.i_dont_have_a_setup", name = name));
                };
                let before = items.len();
                items.retain(|item| {
                    !things
                        .iter()
                        .any(|thing| item.name.to_lowercase().contains(&thing.to_lowercase()))
                });
                if items.len() == before {
                    return Reply::say(t!(
                        "engine.that_isnt_in_it_for",
                        name = name,
                        items = names(items)
                    ));
                }
                t!("engine.done_for", name = name, items = names(items))
            }
            Wish::Is(things) | Wish::Add(things) if things.is_empty() => {
                return Reply::sorry(t!("engine.i_didnt_catch_which_ones"));
            }
            Wish::Is(things) => {
                let mut items = Vec::new();
                for thing in things {
                    match self.find_thing(&thing) {
                        Some(item) if !items.contains(&item) => items.push(item),
                        Some(_) => {}
                        None => missing.push(thing),
                    }
                }
                if items.is_empty() {
                    return Reply::sorry(t!(
                        "engine.i_cant_find_on_this_computer",
                        missing = missing.join(" or ")
                    ));
                }
                let said = t!("engine.got_it_for", name = name, items = names(&items));
                all.insert(name.to_string(), items);
                said
            }
            Wish::Add(things) => {
                let mut items = all.remove(name).unwrap_or_default();
                for thing in things {
                    match self.find_thing(&thing) {
                        Some(item) if !items.contains(&item) => items.push(item),
                        Some(_) => {}
                        None => missing.push(thing),
                    }
                }
                let said = t!("engine.for", name = name, items = names(&items));
                if !items.is_empty() {
                    all.insert(name.to_string(), items);
                }
                said
            }
        };
        if let Err(e) = self.parts.setups.save(&all) {
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        let mut reply = Reply::say(said);
        if !missing.is_empty() {
            reply.text.push_str(&t!(
                "engine.i_cant_find_on_this_computer_2",
                missing = missing.join(" or ")
            ));
        }
        if all.contains_key(name) {
            if !known {
                let example = match name {
                    "work" => "it's time for work".to_string(),
                    _ => format!("set me up for {name}"),
                };
                reply
                    .text
                    .push_str(&t!("engine.say_and_ill_open_all_of", example = example));
            }
            reply = reply.choice(t!("engine.open_them_now"), format!("open my {name} apps"));
        }
        reply
    }

    fn open_setup(&mut self, name: &str, items: &[Item]) -> Reply {
        let installed = (self.parts.apps)();
        let open = self.windows();
        let mut failed = Vec::new();
        for item in items {
            if runner::stopping() {
                break;
            }
            // Something that is already open only needs to come forward.
            if let (Thing::App(_), Some(window)) = (
                &item.thing,
                open.iter().find(|window| window.app == item.name),
            ) {
                self.act_on(window.id, "show");
                continue;
            }
            let reply = match &item.thing {
                Thing::App(id) => match installed.iter().find(|app| app.id == *id) {
                    Some(app) => self.launch_app(app),
                    None => {
                        failed.push(t!("engine.isnt_installed_any_more", name = item.name));
                        continue;
                    }
                },
                Thing::Path(path) if !path.exists() => {
                    failed.push(t!("engine.is_gone", name = item.name));
                    continue;
                }
                Thing::Path(path) => self.launch_target(&item.name, &path.to_string_lossy()),
                Thing::Site(address) => self.launch_target(&item.name, address),
            };
            if !reply.ok {
                failed.push(t!("engine.didnt_open", name = item.name));
            }
        }
        if failed.is_empty() {
            return Reply::say(t!("engine.opening_have_a_good_one", items = names(items)))
                .stepping_aside();
        }
        Reply::sorry(t!(
            "engine.your_setup_is_open_but",
            name = name,
            failed = failed.join(", and ")
        ))
    }

    /// What someone means by a word in a list: an app, a place or a site.
    pub(super) fn find_thing(&self, said: &str) -> Option<Item> {
        if let Some(address) = browser::address(said) {
            return Some(Item {
                name: said.to_string(),
                thing: Thing::Site(address),
            });
        }
        let lower = said.to_lowercase();
        let named = self.learned.app_for(&lower).unwrap_or(said).to_string();
        let app = match apps::find(&(self.parts.apps)(), &named) {
            Found::One(app) => Some(app),
            // Any of them is what the user calls it. The first fits best.
            Found::Several(options) => options.into_iter().next(),
            Found::Nothing => None,
        };
        let place = lower.trim_end_matches(" folder");
        if place != lower || app.is_none() {
            let path = self
                .known_folder(place)
                .or_else(|| Some(self.parts.home.join(paths::expand_home(said))))
                .filter(|path| path.exists());
            if let Some(path) = path {
                return Some(Item {
                    name: paths::friendly(&path),
                    thing: Thing::Path(path),
                });
            }
        }
        app.map(|app| Item {
            name: app.name,
            thing: Thing::App(app.id),
        })
    }

    // -- windows ------------------------------------------------------------

    // -- settings ---------------------------------------------------------

    pub(super) fn hand(&self) -> Hand<'_> {
        Hand {
            runner: self.parts.runner.as_ref(),
            home: &self.parts.home,
            copies: &self.parts.copies,
        }
    }

    pub(super) fn change_setting(&mut self, ask: &Ask) -> Reply {
        if !self.parts.desktop.has_preferences() {
            return Reply::sorry(t!(
                "engine.i_dont_know_where_keeps_that",
                name = self.parts.desktop.name()
            ));
        }
        // The pieces of the desktop have their own way, which also brings a
        // hidden one into sight.
        if let Some(wish) = pieces::of_setting(ask) {
            return self.pieces(pieces::Wish::Change(wish));
        }
        let outcome = self.hand().change(ask);
        if let Err(why) = &outcome {
            // This computer keeps it elsewhere, so the page is the way.
            let panel = panels::best(&(self.parts.panels)(), &ask.setting);
            if let Some(panel) = panel {
                self.log("INFO", &format!("no way to set it: {why}"));
                return self.open_page(&panel, &ask.setting);
            }
        }
        // The desktop has it that way already, and this window doesn't: then
        // the window is meant.
        let already = outcome.as_ref().is_ok_and(|done| done.set.is_empty());
        if already && ask.setting == "text size" {
            let wanted = match &ask.to {
                To::Exactly(percent) => percent.trim_end_matches('%').parse().ok(),
                To::Usual => Some(100.0),
                _ => None,
            };
            let mine = Theme::load().size * 100.0;
            if let Some(wanted) = wanted.filter(|wanted: &f32| (mine - wanted).abs() > 1.0) {
                return self.dress(dress::Wish::Size(wanted / 100.0));
            }
        }
        self.changed(&ask.setting, outcome)
    }

    /// Open the page that has what was asked for. Where no page has it, that is
    /// what I say, with what I can do about the same thing.
    pub(super) fn open_page(&mut self, panel: &panels::Panel, asked: &str) -> Reply {
        let name = &panel.name;
        // Whether the switch is really there is for whoever knows that page. A
        // page that they ask for by its name just opens.
        if self.has_tools() && !settings::wants_the_page(asked) {
            return Reply::sorry(t!("tools.only_a_page", name = name));
        }
        let says = match panels::fit(&(self.parts.panels)(), panel, asked) {
            panels::Fit::Holds => {
                t!("engine.i_cant_change_that_one_myself", name = name)
            }
            panels::Fit::MayHold => t!("engine.i_cant_change_that_one_myself_2", name = name),
            panels::Fit::Not => {
                let reply = Reply::sorry(t!("engine.i_cant_do_that_yet_and"));
                let close = abilities::about(asked);
                return close.into_iter().fold(reply, |reply, ability| {
                    reply.choice(ability.say, ability.say)
                });
            }
        };
        let command = begun(&panel.command);
        match self.bring_up(&format!("the {name} page"), &command) {
            Ok(true) => Reply::say(says).stepping_aside(),
            Ok(false) => Reply::say(t!("engine.its_on_its_way", says = says)).stepping_aside(),
            Err(failed) => Reply {
                text: t!("engine.its_under_in_settings_but_that", name = name),
                ..*failed
            },
        }
    }

    fn dark(&mut self, dark: bool) -> Reply {
        let installed = (self.parts.apps)();
        let outcome = self.hand().dark(dark, &installed);
        let mut reply = self.changed_with(preferences::SHADE, outcome, &|| goes_with(dark));
        // He stays in a look that fits already, or that they made themselves.
        let look = crate::core::theme::Theme::load();
        let other = if dark { "Night" } else { "Day" };
        if reply.ok && look.follows && look.name != other {
            reply.text.push(' ');
            reply
                .text
                .push_str(&match crate::core::theme::ready(&look.name) {
                    Some(_) => t!("dress.stays", name = look.name),
                    None => t!("dress.stays_as_colored").to_string(),
                });
            reply = reply.choice(other, format!("use the {} look", other.to_lowercase()));
        }
        reply
    }

    /// Write down what changed, so it can be put back, and say so.
    pub(super) fn changed(
        &mut self,
        about: &str,
        outcome: Result<preferences::Outcome, String>,
    ) -> Reply {
        self.changed_with(about, outcome, &|| None)
    }

    /// The same, with something of my own that goes along: what it says, and
    /// how it goes back.
    fn changed_with(
        &mut self,
        about: &str,
        outcome: Result<preferences::Outcome, String>,
        along: &dyn Fn() -> Option<(String, String)>,
    ) -> Reply {
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(why) => return Reply::sorry(why),
        };
        for failure in &outcome.failed {
            self.log("WARN", &format!("setting not changed: {failure}"));
        }
        let (also, back) = along().unzip();
        let says = [outcome.says.as_str(), also.as_deref().unwrap_or_default()].join(" ");
        let says = says.trim();
        if outcome.set.is_empty() && back.is_none() {
            return Reply::so_already(says);
        }
        if let Some(clock) = outcome.set.iter().find(|set| is_the_clock(set)) {
            self.counts_to_24 = clock.after.contains("24h");
            said_at::count_to_24(self.counts_to_24);
        }
        self.ran
            .borrow_mut()
            .extend(outcome.set.iter().map(|set| match &set.place {
                Place::Setting { schema, key } => {
                    format!("gsettings set {schema} {key} {}", quote(&set.after))
                }
                Place::File { file, key } => {
                    format!("{}: {key} = {}", paths::friendly(file), set.after)
                }
            }));
        let back = back.into_iter().collect();
        self.remember_change(says, about.to_string(), outcome.set, back)
    }

    pub(super) fn remember_change(
        &mut self,
        says: &str,
        about: String,
        set: Vec<Set>,
        undo: Vec<String>,
    ) -> Reply {
        match self.write_down(about.clone(), set.clone(), undo.clone()) {
            Ok(()) => Reply::say(says).choice(t!("engine.undo"), "undo that"),
            // Something that can't be taken back later is taken back now.
            Err((why, mut change)) => {
                self.log("WARN", &format!("change not written down: {why}"));
                let hand = Hand {
                    runner: self.parts.runner.as_ref(),
                    home: &self.parts.home,
                    copies: &self.parts.copies,
                };
                match hand.put_back(&mut change) {
                    Ok(done) if done.left.is_empty() => {
                        Reply::sorry(t!("engine.i_put_it_back_because", why = why))
                    }
                    _ => Reply::say(t!("engine.i_couldnt_write_down_how_it", says = says)),
                }
            }
        }
    }

    /// How something was, on the disk, before or right after it changes.
    fn write_down(
        &mut self,
        about: String,
        set: Vec<Set>,
        undo: Vec<String>,
    ) -> Result<(), (String, Box<Change>)> {
        // "Do that again" is written down as what it stood for.
        let typed = self.turns.iter().rev().find(|turn| turn.role == "user");
        let asked = match &self.stood_for {
            Some(whole) => whole.clone(),
            None => typed.map(|turn| turn.text.clone()).unwrap_or_default(),
        };
        let change = Change {
            asked,
            when: chrono::Local::now(),
            about,
            set,
            undo,
            part_of: self.part_of,
            own_code: false,
            undone: false,
            tried: false,
            unwritten: false,
        };
        let saved = self.parts.undo.add(change.clone());
        saved.map_err(|why| (why, Box::new(change)))
    }

    pub(super) fn put_back(&mut self, session: &mut Session, what: &PutBack) -> Reply {
        let all = self.parts.undo.all();
        let mut open = all.iter().filter(|change| !change.undone).rev();
        match what {
            PutBack::Everything => self.do_put_back(usize::MAX, None),
            PutBack::About(name) => self.put_back_about(name),
            PutBack::Last => {
                // A chat that just went is what "undo" is about.
                if let Some(reply) = self.bring_back() {
                    return reply;
                }
                let Some(last) = open.next() else {
                    return Reply::say(t!("engine.theres_nothing_for_me_to_undo"));
                };
                let when = last
                    .when
                    .format(&said_at::by_the_clock("%A at %-I:%M %p"))
                    .to_string();
                let about = last.about.clone();
                let own_code = last.own_code;
                let its_time = last.when;
                // "Undo that" after something else would undo the wrong thing.
                // What was undone in the meantime is nothing else.
                let gone_again = |record: &Record| {
                    all.iter().filter(|change| change.undone).any(|change| {
                        let after = change.when.timestamp_millis() - record.time_utc_ms;
                        (0..5_000).contains(&after)
                    })
                };
                let since = self.parts.journal.read().into_iter().rev().find(|record| {
                    record.time_utc_ms > last.when.timestamp_millis()
                        && safety::assess(&record.command).needs_confirmation()
                        && !gone_again(record)
                });
                let old = chrono::Local::now() - last.when > chrono::Duration::minutes(30);
                if since.is_some() || old {
                    let first = since.map_or(String::new(), |record| {
                        t!(
                            "engine.i_cant_undo_a_command_has",
                            command = shorten(&record.command, 40)
                        )
                    });
                    session.pending = Some(if own_code {
                        Pending::UndoSelfChange
                    } else {
                        Pending::PutBack(its_time)
                    });
                    return Reply::ask(
                        t!(
                            "engine.the_last_thing_i_can_undo",
                            first = first,
                            when = when,
                            about = about
                        ),
                        "yes",
                    );
                }
                if own_code {
                    return self.undo_self_change(session);
                }
                self.do_put_back(1, None)
            }
        }
    }

    /// "Undo the folders": the newest change those words are about.
    fn undo_by_name(&mut self, text: &str) -> Option<Reply> {
        let low = text.to_lowercase();
        let words: Vec<&str> = low
            .strip_prefix("undo ")?
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() > 2)
            .filter(|w| {
                ![
                    "the", "that", "those", "these", "all", "making", "made", "you", "just", "new",
                ]
                .contains(w)
            })
            .map(|w| w.trim_end_matches('s'))
            .collect();
        if words.is_empty() || words.len() > 6 {
            return None;
        }
        let all = self.parts.undo.all();
        let meant = all.iter().rev().find(|change| {
            let about = format!("{} {}", change.about, change.asked).to_lowercase();
            !change.undone && !change.own_code && words.iter().all(|w| about.contains(w))
        })?;
        let about = meant.about.clone();
        Some(self.do_put_back(1, Some(&about)))
    }

    /// The newest change to something, by its name: "dock" is "the dock".
    pub(super) fn put_back_about(&mut self, name: &str) -> Reply {
        let the = format!("the {name}");
        let has = |about: &str| {
            let all = self.parts.undo.all();
            all.iter().any(|c| !c.undone && c.about == about)
        };
        let about = if !has(name) && has(&the) { &the } else { name };
        self.do_put_back(1, Some(about))
    }

    pub(super) fn do_put_back(&mut self, how_many: usize, about: Option<&str>) -> Reply {
        let mut all = self.parts.undo.all();
        let (mut done, mut left, mut beside) = (Vec::new(), Vec::new(), Vec::new());
        let mut any_step = false;
        let mut asked = String::new();
        let mut trouble = None;
        // All that one ask came to is one thing to take back.
        let only_last = how_many == 1 && about.is_none();
        let mut open = all.iter().rev().filter(|c| !c.undone && !c.own_code);
        let job = open.clone().next().and_then(|c| c.part_of);
        let of_the_job = match job.filter(|_| only_last) {
            Some(job) => open.by_ref().take_while(|c| c.part_of == Some(job)).count(),
            None => 0,
        };
        let how_many = how_many.max(of_the_job);
        for change in all
            .iter_mut()
            .rev()
            .filter(|c| !c.undone && !c.own_code && about.is_none_or(|about| c.about == about))
            .take(how_many)
        {
            // Where the newest message is, is a setting of my own.
            for back in change.undo.iter().filter_map(|c| c.strip_prefix(NEWEST)) {
                self.settings.window.newest_at_bottom = back == "true";
                if let Err(e) = self.settings.save() {
                    self.log("WARN", &format!("order of messages not kept: {e}"));
                }
            }
            for back in change.undo.iter().filter_map(|c| c.strip_prefix(OWN)) {
                self.own_settings_back(back);
            }
            let had_steps = !change.undo.is_empty();
            match self.hand().put_back(change) {
                Ok(Done {
                    left: others,
                    beside: newer,
                }) => {
                    beside.extend(newer);
                    change.undone = true;
                    if let Some(clock) = change.set.iter().find(|set| is_the_clock(set)) {
                        self.counts_to_24 =
                            clock.before.as_ref().is_some_and(|b| b.contains("24h"));
                        said_at::count_to_24(self.counts_to_24);
                    }
                    any_step |= had_steps;
                    if others.len() < change.set.len() || had_steps {
                        asked.clone_from(&change.asked);
                        done.push(change.about.clone());
                    }
                    left.extend(others);
                }
                Err(why) => {
                    let why = why.trim_end_matches('.');
                    let mut says = match had_steps {
                        false => t!(
                            "engine.i_couldnt_put_the_back",
                            about = change.about,
                            why = why
                        ),
                        true => t!("engine.i_couldnt_undo_that", why = why),
                    };
                    // It doesn't stand in the way of what was done before it.
                    if std::mem::replace(&mut change.tried, true) {
                        change.undone = true;
                        says = [&says, " ", t!("engine.i_leave_that_one")].concat();
                    }
                    trouble = Some(says);
                    break;
                }
            }
        }
        if done.is_empty() && left.is_empty() && trouble.is_none() {
            return Reply::say(t!("engine.theres_nothing_like_that_for_me"));
        }
        if let Err(e) = self.parts.undo.save(all) {
            self.log("WARN", &format!("undo not written down: {e}"));
        }
        if let Some(trouble) = trouble {
            done.dedup();
            return Reply::sorry(match done.is_empty() {
                true => trouble,
                false => t!(
                    "engine.back_and_then",
                    done = done.join(", "),
                    trouble = trouble
                ),
            });
        }
        done.sort();
        done.dedup();
        let one_step = any_step && done.len() == 1;
        let mut says = match done.len() {
            2.. if of_the_job > 1 => t!("engine.all_of_it_is_undone").to_string(),
            0 => t!("engine.i_left_it_as_it_is").to_string(),
            1 if one_step => self.back_again(&done[0], &asked),
            1 if done[0] == ALL_SETTINGS => t!("engine.your_settings_are_back").to_string(),
            1..=3 if !any_step => t!(
                "engine.the_is_back_how_it_was",
                done = done.join(" and the ")
            ),
            n => t!("engine.i_put_things_back_how_they", count = n),
        };
        if !left.is_empty() {
            left.sort();
            left.dedup();
            says += &t!(
                "engine.youve_changed_this_since_so_i",
                left = left.join(", ")
            );
        }
        if let [first, others @ ..] = beside.as_slice() {
            let also = match others.len() {
                0 => String::new(),
                n => format!(" and {n} more"),
            };
            says += &t!(
                "engine.you_worked_on_it_since_so",
                first = paths::friendly(first),
                also = also
            );
        }
        Reply::say(says)
    }

    /// What someone sees now that a change was taken back, and not what the
    /// change was called.
    fn back_again(&self, about: &str, asked: &str) -> String {
        if let Some(says) = self.piece_again(about, asked) {
            return says;
        }
        let start = |thing: &str| {
            let mut letters = thing.chars();
            letters.next().map_or(String::new(), |first| {
                first.to_uppercase().collect::<String>() + letters.as_str()
            })
        };
        let after = |verb: &str| about.strip_prefix(verb);
        // Names of files keep their own spelling.
        if let Some(thing) = after("made ") {
            return t!("engine.is_gone_again", thing = thing);
        }
        if let Some((thing, _)) = after("moved ").and_then(|rest| rest.split_once(" to ")) {
            return t!("engine.is_back_where_it_was", thing = thing);
        }
        if let Some((thing, _)) = after("renamed ").and_then(|rest| rest.split_once(" to ")) {
            return t!("engine.its_called_again", thing = thing);
        }
        if let Some((thing, _)) = after("copied ").and_then(|rest| rest.split_once(" to ")) {
            return t!("engine.the_copy_of_is_gone_again", thing = thing);
        }
        if let Some(thing) = after("changed ") {
            return t!("engine.is_how_it_was", thing = thing);
        }
        if let Some((thing, _)) = after("put ").and_then(|rest| rest.split_once(" back from")) {
            return t!("engine.is_in_the_trash_again", thing = thing);
        }
        if about == "where i am" || about == "where I am" {
            return t!("engine.im_back_where_i_was").to_string();
        }
        if about.starts_with("the ") {
            return t!("engine.i_put_back", about = about);
        }
        if about.starts_with("what ") {
            return t!("engine.is_how_it_was", thing = start(about));
        }
        // A job of several steps goes by what they typed for it.
        if about == asked.trim() {
            return t!("engine.undone_from_before", asked = shorten(asked, 40));
        }
        if about.contains(['"', ' ']) {
            return t!("engine.undone", about = about);
        }
        t!("engine.the_is_how_it_was", about = about)
    }

    fn what_i_changed(&self) -> Reply {
        let open: Vec<String> = self
            .parts
            .undo
            .all()
            .iter()
            .rev()
            .filter(|change| !change.undone)
            .take(SHOWN_LINES)
            .map(|c| {
                format!(
                    "{}  {}  (\"{}\")",
                    c.when.format(&said_at::by_the_clock("%b %e, %-I:%M %p")),
                    c.about,
                    c.asked
                )
            })
            .collect();
        match open.len() {
            0 => Reply::say(t!("engine.nothing_of_yours_that_is_still")),
            1 => Reply::say(t!("engine.one_thing")),
            n => Reply::say(t!("engine.things_newest_first", count = n)),
        }
        .details(open.join("\n"))
    }

    fn power(&mut self, session: &mut Session, action: PowerAction) -> Reply {
        if !action.needs_confirmation() {
            return self.do_power(action);
        }
        if action == PowerAction::RestartToFirmware {
            return self.go_to_the_setup_screen(session);
        }
        if self.may_just_go(action) {
            return self.do_power(action);
        }
        session.pending = Some(Pending::Power(action));
        self.ask_about_power(action)
    }

    pub(super) fn ask_about_power(&self, action: PowerAction) -> Reply {
        let private = match self.is_private() {
            true => t!("engine.this_private_chat_goes_too"),
            false => "",
        };
        let ask = t!(
            "engine.want_me_to_anything_unsaved_will",
            describe = action.describe(),
            private = private
        );
        // Going off in the middle can leave a program half installed.
        let goes_off = matches!(
            action,
            PowerAction::ShutDown | PowerAction::Restart | PowerAction::RestartToFirmware
        );
        match goes_off.then(|| self.what_installs()).flatten() {
            Some(says) => Reply::ask(
                t!("updating.before_it_goes_off", says = says, ask = ask),
                "yes",
            ),
            None => {
                let mut reply = Reply::ask(ask, "yes");
                if let Some(label) = going::label(action).filter(|_| !self.is_private()) {
                    reply.choices.insert(1, Choice::new(label, "always"));
                }
                reply
            }
        }
    }

    pub(super) fn do_power(&mut self, action: PowerAction) -> Reply {
        let Some(command) = self.parts.desktop.power_command(action) else {
            return Reply::sorry(t!(
                "engine.i_dont_have_a_way_to_2",
                describe = action.describe()
            ));
        };
        // What matters is on disk before the machine goes away.
        self.log("INFO", &format!("power action: {command}"));
        let outcome = self.run_quietly(&command);
        if outcome.success() {
            Reply::say(match action {
                PowerAction::ShutDown => t!("engine.shutting_down_see_you"),
                PowerAction::Restart => t!("engine.restarting_back_in_a_minute"),
                PowerAction::RestartToFirmware => t!("engine.restarting_into_the_setup_screen"),
                PowerAction::Sleep => t!("engine.good_night"),
                PowerAction::Lock => t!("engine.locked"),
                PowerAction::LogOut => t!("engine.logging_you_out_see_you"),
            })
            .stepping_aside()
        } else {
            self.parts
                .journal
                .append(&Record::new(&command, &self.parts.home, &outcome));
            Reply::sorry(t!("engine.i_couldnt", describe = action.describe()))
                .details(outcome.stderr)
        }
    }

    fn fact(&mut self, session: &mut Session, fact: &Fact) -> Reply {
        let now = chrono::Local::now();
        match fact {
            Fact::Time => Reply::say(
                now.format(&said_at::by_the_clock(t!("engine.its_i_m_p")))
                    .to_string(),
            ),
            Fact::Date => Reply::say(now.format(t!("engine.its_a_b_d_y")).to_string()),
            Fact::Battery => {
                let out = self.run_quietly(
                    "cat /sys/class/power_supply/BAT*/capacity /sys/class/power_supply/BAT*/status",
                );
                let mut lines = out.stdout.lines();
                match lines.next().and_then(|l| l.trim().parse::<u8>().ok()) {
                    Some(level) => {
                        let state = match lines.last().map(str::trim) {
                            Some("Charging") => " and charging",
                            Some("Full") => " and full",
                            _ => "",
                        };
                        Reply::say(t!("engine.the_battery_is_at", level = level, state = state))
                    }
                    None => Reply::say(t!("engine.this_computer_doesnt_have_a_battery")),
                }
            }
            Fact::DiskSpace => {
                let out = self.run_quietly("df -B1 --output=size,avail ~ | tail -1");
                let numbers: Vec<u64> = out
                    .stdout
                    .split_whitespace()
                    .filter_map(|n| n.parse().ok())
                    .collect();
                match numbers.as_slice() {
                    [size, free] if *size > 0 => {
                        let reply = Reply::say(t!(
                            "engine.free_out_of",
                            free = find::human_size(*free),
                            size = find::human_size(*size)
                        ));
                        if free * 10 < *size {
                            reply.choice(
                                t!("engine.whats_taking_up_space_2"),
                                "what's taking up space",
                            )
                        } else {
                            reply
                        }
                    }
                    _ => Reply::sorry(t!("engine.i_couldnt_read_the_disk")).details(out.stderr),
                }
            }
            Fact::FolderSize(folder) => {
                let Some(path) = self.folder(folder) else {
                    return Reply::missed(t!(
                        "engine.i_cant_find_a_folder_called",
                        folder = folder
                    ));
                };
                let command = format!(
                    "du -axb --max-depth=1 {} 2>/dev/null | sort -rn | head -9",
                    quote(&path.to_string_lossy())
                );
                let out = self
                    .parts
                    .runner
                    .run(&command, &path, Duration::from_secs(60));
                let sizes: Vec<(u64, &str)> = out
                    .stdout
                    .lines()
                    .filter_map(|l| l.split_once('\t'))
                    .filter_map(|(size, name)| Some((size.parse().ok()?, name)))
                    .collect();
                let Some((total, _)) = sizes.first() else {
                    return Reply::sorry(t!("engine.i_couldnt_measure_that_folder"));
                };
                let biggest = sizes.get(1).map_or(String::new(), |(size, name)| {
                    let name = Path::new(name).file_name().unwrap_or_default();
                    t!(
                        "engine.the_biggest_thing_in_it_is",
                        name = name.to_string_lossy(),
                        size = find::human_size(*size)
                    )
                });
                let rest: Vec<String> = sizes
                    .iter()
                    .skip(1)
                    .map(|(size, name)| {
                        format!(
                            "{:>8}  {}",
                            find::human_size(*size),
                            paths::friendly(Path::new(name))
                        )
                    })
                    .collect();
                Reply::say(t!(
                    "engine.holds",
                    path = paths::friendly(&path),
                    total = find::human_size(*total),
                    biggest = biggest
                ))
                .details(rest.join("\n"))
            }
            Fact::Memory => {
                let out = self.run_quietly("cat /proc/meminfo");
                let kb = |name: &str| {
                    out.stdout
                        .lines()
                        .find_map(|l| l.strip_prefix(name))
                        .and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok())
                };
                match (kb("MemTotal:"), kb("MemAvailable:")) {
                    (Some(total), Some(free)) => Reply::say(t!(
                        "engine.of_memory_is_in_use_out",
                        free = find::human_size((total - free) * 1024),
                        total = find::human_size(total * 1024)
                    )),
                    _ => Reply::sorry(t!("engine.i_couldnt_read_the_memory_use")),
                }
            }
            Fact::Hungry => self.what_takes_the_most(session),
            Fact::Busy => self.what_works_the_hardest(session),
            Fact::Running => self.what_runs(),
            Fact::Network => {
                let out = self.run_quietly(
                    "nmcli -t -f NAME,TYPE connection show --active 2>/dev/null | grep -v loopback | head -3; \
                     echo; hostname -I",
                );
                let (names, address) = out.stdout.split_once("\n\n").unwrap_or(("", &out.stdout));
                let address = address.split_whitespace().next().unwrap_or_default();
                let name = names.lines().next().and_then(|l| l.split(':').next());
                match (name, address) {
                    (_, "") => Reply::sorry(t!("engine.this_computer_isnt_connected_to_a")),
                    (Some(name), address) if !name.is_empty() => Reply::say(t!(
                        "engine.youre_connected_through_the_address_is",
                        name = name,
                        address = address
                    )),
                    (_, address) => Reply::say(t!(
                        "engine.youre_connected_the_address_is",
                        address = address
                    )),
                }
            }
            Fact::Health => self.health(),
            Fact::Situation => Reply::say((self.parts.situation)().in_words()),
            Fact::System => {
                let out = self.run_quietly(
                    ". /etc/os-release; echo \"$PRETTY_NAME\"; echo \"Linux $(uname -r)\"; \
                     lscpu | sed -n 's/^Model name: *//p'; \
                     lspci 2>/dev/null | sed -n 's/.*VGA[^:]*: //p'",
                );
                let mut lines = out.stdout.lines();
                let text = match (lines.next(), lines.next()) {
                    (Some(system), Some(kernel)) if !system.is_empty() => {
                        t!(
                            "engine.this_is_talkos_on_the_kernel",
                            env = crate::core::this_version(),
                            system = system,
                            kernel = kernel
                        )
                    }
                    _ => t!("engine.this_is_talkos_based_on_ubuntu").to_string(),
                };
                Reply::say(text).details(out.stdout)
            }
        }
    }

    /// The same as facts, for whoever puts them into an answer.
    pub(super) fn health_facts(&mut self) -> String {
        let checked = self.check_the_computer();
        let parts = self.each_part(&checked);
        let wrong = match checked.wrong.is_empty() {
            true => t!("health.nothing_wrong").to_string(),
            false => t!("health.wrong", list = checked.wrong.join("; ")),
        };
        [wrong, parts].join("\n")
    }

    /// "Is anything wrong with my computer?", from what the system reports.
    fn health(&mut self) -> Reply {
        let checked = self.check_the_computer();
        let parts = self.each_part(&checked);
        let Checked {
            wrong,
            looked,
            services,
            complaints,
            restart,
            ..
        } = checked;
        let looked = match looked.split_last() {
            None => return Reply::sorry(t!("engine.i_couldnt_get_an_answer_from")),
            Some((only, [])) => t!("engine.i_looked_at", only = only),
            Some((last, rest)) => t!(
                "engine.i_looked_at_and",
                rest = rest.join(", "),
                last = last
            ),
        };
        let mut reply = match wrong.as_slice() {
            [] => Reply::say(t!("engine.nothing_that_i_can_see", looked = looked)),
            [one] => Reply::say(t!("engine.one_thing_2", one = one)),
            many => Reply::say(t!(
                "engine.things",
                count = many.len(),
                list = many.join("; ")
            )),
        };
        if restart {
            reply.text.push_str(t!("engine.an_update_is_waiting_for_a"));
        }
        if wrong.iter().any(|w| w.contains("% full")) {
            reply = reply.choice(
                t!("engine.whats_taking_up_space_2"),
                "what's taking up space",
            );
        }
        if let [one] = services.as_slice() {
            let log = format!("$ journalctl -u {one} -b -n 30 --no-pager");
            reply = reply.choice(t!("engine.see_s_log", one = one), log);
        }
        reply.details(match complaints.is_empty() {
            true => parts,
            false => [parts, complaints].join("\n\n"),
        })
    }

    pub(super) fn check_the_computer(&self) -> Checked {
        let mut wrong: Vec<String> = Vec::new();
        // Only what really answered counts as looked at.
        let mut looked: Vec<&str> = Vec::new();
        let failed = self.run_quietly("systemctl --failed --plain --no-legend --quiet");
        if failed.success() {
            looked.push("the services");
        }
        let services: Vec<String> = failed
            .stdout
            .lines()
            .filter_map(|l| l.split_whitespace().next())
            .map(str::to_string)
            .collect();
        match services.as_slice() {
            [] => {}
            [one] => wrong.push(t!("engine.failed_to_start_or_crashed", one = one)),
            many => wrong.push(t!(
                "engine.services_failed",
                count = many.len(),
                names = many.join(", ")
            )),
        }
        let disks = self.run_quietly(super::trouble::WHAT_FILLS_UP);
        if disks.success() {
            looked.push("the disks");
        }
        for line in disks.stdout.lines().skip(1) {
            let words: Vec<&str> = line.split_whitespace().collect();
            if let [_, _, _, _, used, place, ..] = words.as_slice() {
                let full: u32 = used.trim_end_matches('%').parse().unwrap_or(0);
                if full >= 90 {
                    let full = t!("trouble.the_disk_is_full", place = place, full = full);
                    wrong.push(full);
                }
            }
        }
        let memory = self.run_quietly("cat /proc/meminfo");
        let kb = |name: &str| {
            memory
                .stdout
                .lines()
                .find_map(|l| l.strip_prefix(name))
                .and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok())
        };
        if let (Some(total), Some(free)) = (kb("MemTotal:"), kb("MemAvailable:")) {
            looked.push("the memory");
            if free * 20 < total {
                wrong.push(t!("trouble.the_memory_is_full").to_string());
            }
        }
        // The kernel's own complaints about disks and memory are rare, and
        // worth hearing. Everyday errors in the log are not.
        if self.look_up("journalctl -k -b -n 1 -q").stdout.trim() != "" {
            looked.push("the system log");
        }
        let kernel = self.run_quietly(
            "journalctl -k -b -p err -q --no-pager -o cat 2>/dev/null \
             | grep -iE 'I/O error|out of memory|hardware error|EXT4-fs error|thermal' | tail -n 3",
        );
        let complaints = kernel.stdout.trim().to_string();
        if !complaints.is_empty() {
            wrong.push(t!("trouble.the_log_has_errors").to_string());
        }
        let failing = self.trouble_with_drives();
        for trouble in &failing {
            wrong.insert(0, trouble.in_short());
        }
        let restart = self.run_quietly("cat /run/reboot-required").success();
        Checked {
            wrong,
            looked,
            services,
            drives: failing.len(),
            complaints,
            restart,
        }
    }

    // -- files ------------------------------------------------------------

    /// A standard folder by its everyday name.
    pub(super) fn known_folder(&self, said: &str) -> Option<PathBuf> {
        let standard = |found: Option<PathBuf>, name: &str| {
            // Folder names are translated on some systems, so ask first.
            found
                .filter(|path| path.starts_with(&self.parts.home))
                .unwrap_or_else(|| self.parts.home.join(name))
        };
        let path = match said {
            "home" | "home directory" | "directory" | "folder" | "home folder" | "user folder"
            | "user directory" | "personal folder" | "own folder" | "main folder" | "~" => {
                self.parts.home.clone()
            }
            "documents" => standard(dirs::document_dir(), "Documents"),
            "downloads" | "download" => standard(dirs::download_dir(), "Downloads"),
            "desktop" => standard(dirs::desktop_dir(), "Desktop"),
            "pictures" | "photos" | "images" => standard(dirs::picture_dir(), "Pictures"),
            "music" | "songs" => standard(dirs::audio_dir(), "Music"),
            "videos" | "movies" => standard(dirs::video_dir(), "Videos"),
            _ => return None,
        };
        path.is_dir().then_some(path)
    }

    /// A folder by everyday name, path, or a name somewhere under home.
    /// Their home folder, or one around it, also when a link leads there.
    pub(super) fn is_the_whole_home(&self, path: &Path) -> bool {
        let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        real(&self.parts.home).starts_with(real(path))
    }

    pub(super) fn folder(&self, said: &str) -> Option<PathBuf> {
        let lower = said.trim().to_lowercase();
        if let Some(path) = self.known_folder(&lower) {
            return Some(path);
        }
        self.folder_called(said).or_else(|| self.shortened(&lower))
    }

    /// "dls", "docs", "vids": the first letter of a folder and some of the
    /// others, in their order, as long as only one folder fits.
    fn shortened(&self, said: &str) -> Option<PathBuf> {
        if !(3..=6).contains(&said.len()) || !said.chars().all(char::is_alphabetic) {
            return None;
        }
        let fits = |name: &str| {
            let name = name.to_lowercase();
            let mut letters = name.chars();
            name.chars().next() == said.chars().next()
                && said.chars().all(|c| letters.any(|l| l == c))
        };
        let mut fitting = std::fs::read_dir(&self.parts.home)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.path().is_dir() && fits(&entry.file_name().to_string_lossy()));
        let one = fitting.next()?.path();
        fitting.next().is_none().then_some(one)
    }

    fn folder_called(&self, said: &str) -> Option<PathBuf> {
        let direct = self.parts.home.join(paths::expand_home(said));
        if direct.is_dir() {
            return Some(direct);
        }
        // Written out as a path, it is that folder in any case or none at all.
        if said.contains('/') {
            return paths::in_any_case(&direct).filter(|path| path.is_dir());
        }
        let query = Query {
            words: said.split_whitespace().map(str::to_string).collect(),
            kind: Some(Kind::Folder),
            ..Query::default()
        };
        self.files_in(&self.parts.home, &query, 1)
            .pop()
            .map(|hit| hit.path)
    }

    /// The folder to look into or to take something from. Where something goes is
    /// not looked up this way.
    fn folder_by_any_spelling(&self, said: &str) -> Option<PathBuf> {
        let real = || match self.really_called(&[said, "/"].concat(), &self.parts.home) {
            Real::One(path) => Some(path),
            _ => None,
        };
        self.folder(said).or_else(real)
    }

    fn find_files(&mut self, session: &mut Session, request: &FileRequest) -> Reply {
        let root = match &request.folder {
            Some(said) => match self.folder_by_any_spelling(said) {
                Some(path) => path,
                None => {
                    return Reply::missed(t!("engine.i_cant_find_a_folder_called_2", said = said))
                }
            },
            None => self.parts.home.clone(),
        };
        let mut query = Query {
            words: request.words.clone(),
            kind: request.kind,
            changed_since: request.within.map(|within| SystemTime::now() - within),
            larger_than: None,
            largest_first: request.largest_first,
            ..Query::default()
        };
        let mut hits = self.files_in(&root, &query, 9);
        if hits.is_empty() && query.kind.is_some() && !query.words.is_empty() {
            // People say file for a folder, and document for a sheet.
            query.kind = None;
            hits = self.files_in(&root, &query, 9);
        }
        if hits.is_empty() {
            let what = match (request.words.join(" "), request.kind) {
                (words, _) if !words.is_empty() => format!("anything called {words}"),
                (_, Some(kind)) => format!("any {} like that", kind.plural()),
                _ => "anything like that".to_string(),
            };
            let reply = Reply::missed(t!("engine.i_didnt_find", what = what));
            return if request.words.is_empty() {
                reply
            } else {
                let words = request.words.join(" ");
                reply.choice(
                    t!("engine.look_inside_files"),
                    format!("find files about {words}"),
                )
            };
        }
        if !request.largest_first {
            return self.these_places(session, &hits, &request.words.join(" "));
        }
        let mut reply = Reply::say(match hits.len() {
            1 => t!("engine.this_is_the_only_one").to_string(),
            _ => t!("engine.here_are_the_biggest_ones").to_string(),
        });
        for hit in &hits {
            let path = paths::friendly(&hit.path);
            let size = find::human_size(hit.size);
            reply = reply.choice(format!("{path}  ({size})"), format!("open {path}"));
        }
        reply
    }

    fn search_in_files(&mut self, session: &mut Session, topic: &str) -> Reply {
        let folders = self.settings.files.indexed_folders.clone();
        let Some(index) = self.parts.files.as_mut().filter(|_| !folders.is_empty()) else {
            let mut reply = Reply::sorry(t!("engine.i_only_read_inside_folders_youve"));
            reply.choices = self.which_to_add().choices;
            return reply;
        };
        let roots: Vec<PathBuf> = folders.iter().map(|f| paths::expand_home(f)).collect();
        if let Err(e) = index.update(&roots) {
            self.log("WARN", &format!("file index update failed: {e}"));
        }
        let hits = match self.parts.files.as_ref().map(|i| i.search(topic, 6)) {
            Some(Ok(hits)) => hits,
            Some(Err(e)) => return Reply::sorry(t!("engine.i_couldnt_search_your_files", e = e)),
            None => Vec::new(),
        };
        // A list of logins isn't opened for anybody, so no piece of it is
        // shown or handed on either.
        let hits: Vec<_> = hits
            .into_iter()
            .filter(|hit| !super::stays_here::may_hold_one(&hit.path))
            .collect();
        if hits.is_empty() {
            return Reply::sorry(t!(
                "engine.nothing_in_mentions",
                folders = folders.join(" or "),
                topic = topic
            ));
        }
        session.results = hits
            .iter()
            .map(|hit| {
                let text = readable(&hit.path).unwrap_or_else(|| hit.excerpt.clone());
                Evidence::new(paths::friendly(&hit.path), text)
            })
            .collect();
        let excerpts: Vec<String> = hits
            .iter()
            .enumerate()
            .map(|(i, hit)| {
                format!(
                    "{}. {}\n   {}",
                    i + 1,
                    paths::friendly(&hit.path),
                    hit.excerpt
                )
            })
            .collect();
        let mut reply = Reply::say(t!(
            "engine.of_your_files_mention_that_say",
            count = hits.len()
        ))
        .details(excerpts.join("\n"));
        for hit in &hits {
            let path = paths::friendly(&hit.path);
            reply = reply.choice(path.clone(), format!("open {path}"));
        }
        reply
    }

    fn change_files(&mut self, session: &mut Session, change: FileChange) -> Reply {
        match change {
            FileChange::List(said) => {
                let Some(folder) = self.folder_by_any_spelling(&said) else {
                    return Reply::missed(t!("engine.i_cant_find_a_folder_called_2", said = said));
                };
                if let Some(no) = self.shut_out(&folder, true) {
                    return no;
                }
                let mut names: Vec<String> = std::fs::read_dir(&folder)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
                        if is_dir {
                            name + "/"
                        } else {
                            name
                        }
                    })
                    .filter(|name| !name.starts_with('.'))
                    .collect();
                names.sort_by_key(|n| n.to_lowercase());
                let shown = paths::friendly(&folder);
                if names.is_empty() {
                    return Reply::say(t!("engine.is_empty", shown = shown));
                }
                let more = names.len().saturating_sub(SHOWN_LINES);
                let count = names.len();
                names.truncate(SHOWN_LINES);
                if more > 0 {
                    names.push(format!("and {more} more"));
                }
                Reply::say(t!("engine.has_in_it", shown = shown, count = count))
                    .details(names.join("\n"))
                    .choice(t!("engine.open_it"), format!("open {shown}"))
            }
            FileChange::MakeFolder { name, folder } => {
                let parent = match folder {
                    Some(said) => match self.folder(&said) {
                        Some(path) => path,
                        None => {
                            return Reply::missed(t!(
                                "engine.i_cant_find_a_folder_called_2",
                                said = said
                            ))
                        }
                    },
                    None => self.cwd(session),
                };
                if name.contains('/') || name == ".." {
                    return Reply::sorry(t!("engine.a_folder_name_cant_have_a"));
                }
                let path = parent.join(&name);
                if let Some(no) = self.shut_out(&parent, false) {
                    return no;
                }
                // Creating an empty folder loses nothing, so no question.
                match std::fs::create_dir(&path) {
                    Ok(()) => {
                        self.at_hand.note(&path);
                        let shown = paths::friendly(&path);
                        // Only ever removes it while it is still empty.
                        let undo = format!("rmdir -- {}", quote(&path.to_string_lossy()));
                        let place = match parent.strip_prefix(&self.parts.home) {
                            Ok(rest) if rest.as_os_str().is_empty() => "your home folder".into(),
                            Ok(rest) if rest.components().count() == 1 => {
                                format!("your {} folder", rest.display())
                            }
                            _ => paths::friendly(&parent),
                        };
                        let says = t!(
                            "engine.made_it_the_folder_is_in",
                            name = name,
                            place = place
                        );
                        self.remember_change(&says, format!("made {shown}"), Vec::new(), vec![undo])
                            .choice(t!("engine.open_it"), format!("open {shown}"))
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Reply::sorry(t!(
                        "engine.theres_already_a_in",
                        name = name,
                        parent = paths::friendly(&parent)
                    )),
                    Err(e) => Reply::sorry(t!("engine.i_couldnt_make_it", e = e)),
                }
            }
            FileChange::Trash {
                what,
                folder,
                older_than_days,
            } => self.trash(session, &what, folder.as_deref(), older_than_days),
            FileChange::Copy { from, to, except } => {
                let source = match self.one_file(session, &from) {
                    Ok(path) => path,
                    Err(reply) => {
                        let but = except.map_or(String::new(), |e| format!(" except {e}"));
                        return for_each(*reply, |path| format!("copy {path} to {to}{but}"));
                    }
                };
                let target = self.destination(session, &to);
                self.copy_file(session, &source, &target, except)
            }
            FileChange::Duplicate { from, name } => {
                let source = match self.one_file(session, &from) {
                    Ok(path) => path,
                    Err(reply) => {
                        return for_each(*reply, |path| match &name {
                            Some(name) => format!("make a copy of {path} called {name}"),
                            None => format!("make a copy of {path}"),
                        })
                    }
                };
                let target = beside(&source, name.as_deref());
                self.copy_file(session, &source, &target, None)
            }
            FileChange::Move { from, to } => {
                let source = match self.one_file(session, &from) {
                    Ok(path) => path,
                    Err(reply) => {
                        let (verb, to) = match to.strip_suffix('/') {
                            Some(folder) => ("move", folder),
                            None => ("rename", to.as_str()),
                        };
                        return for_each(*reply, |path| [verb, path, "to", to].join(" "));
                    }
                };
                // "rename a to b" stays in the same folder.
                let into = to.strip_suffix('/').filter(|name| !name.contains('/'));
                if let Some(name) = into.filter(|name| self.folder(name).is_none()) {
                    return Reply::missed(t!("engine.i_cant_find_a_folder_called_3", name = name))
                        .choice(t!("engine.make_it"), format!("make a folder called {name}"));
                }
                let to = into.unwrap_or(&to).to_string();
                // "Rename old taxes to taxes" finds the folder itself by that.
                let there = self.folder(&to).filter(|folder| *folder != source);
                let target = match there.filter(|_| !to.contains('.')) {
                    Some(folder) => folder,
                    None if to.contains('/') => self.cwd(session).join(paths::expand_home(&to)),
                    // It stays the kind of file it is.
                    None => match source
                        .extension()
                        .filter(|_| source.is_file() && !to.contains('.'))
                    {
                        Some(ending) => {
                            source.with_file_name(format!("{to}.{}", ending.to_string_lossy()))
                        }
                        None => source.with_file_name(&to),
                    },
                };
                if target.is_file() {
                    return Reply::sorry(t!(
                        "engine.theres_already_a",
                        target = paths::friendly(&target)
                    ));
                }
                // A path to a folder that isn't there is a place as well.
                if to.contains('/') && !target.exists() && target.extension().is_none() {
                    let name = paths::friendly(&target);
                    return Reply::missed(t!("engine.i_cant_find_a_folder_called_3", name = name));
                }
                let plan = Plan::new(
                    t!(
                        "engine.move_to",
                        source = paths::friendly(&source),
                        target = paths::friendly(&target)
                    ),
                    vec![format!(
                        "mv -n -- {} {}",
                        quote(&source.to_string_lossy()),
                        quote(&target.to_string_lossy())
                    )],
                );
                let landed = match (target.is_dir(), source.file_name()) {
                    (true, Some(name)) => target.join(name),
                    _ => target.clone(),
                };
                if landed.exists() {
                    return Reply::sorry(t!(
                        "engine.theres_already_a_2",
                        landed = paths::friendly(&landed)
                    ));
                }
                self.at_hand.note(&landed);
                let same_place = source.parent() == landed.parent();
                let plan = plan.with_undo(
                    match landed.file_name().filter(|_| same_place) {
                        Some(name) => t!(
                            "engine.renamed_to",
                            source = paths::friendly(&source),
                            name = name.to_string_lossy()
                        ),
                        None => t!(
                            "engine.moved_to",
                            source = paths::friendly(&source),
                            landed = paths::friendly(&landed)
                        ),
                    },
                    vec![back_again(&landed, &source)],
                );
                self.propose(session, plan, &mut |_| {})
            }
        }
    }

    /// Deleting means the trash, where things can be taken back out.
    fn trash(
        &mut self,
        session: &mut Session,
        what: &str,
        folder: Option<&str>,
        older_than_days: Option<u64>,
    ) -> Reply {
        let lower = what.to_lowercase();
        let vague = [
            "everything",
            "all",
            "all files",
            "all my files",
            "it",
            "them",
            "that",
            "this",
        ];
        // With a folder and an age, "files" is clear enough: the loose ones.
        let loose = older_than_days.is_some()
            && folder.is_some()
            && ["files", "the files", "all files", "everything", "things"]
                .contains(&lower.as_str());
        if vague.contains(&lower.as_str()) && !loose {
            return Reply::sorry(t!("engine.i_need_you_to_name_what"));
        }
        let root = match folder {
            Some(said) => match self.folder_by_any_spelling(said) {
                Some(path) => path,
                None => {
                    return Reply::missed(t!("engine.i_cant_find_a_folder_called_2", said = said))
                }
            },
            None => self.cwd(session),
        };
        // "all .log files", "*.tmp"
        let extension = lower
            .split_whitespace()
            .find_map(|w| w.trim_start_matches('*').strip_prefix('.'))
            .filter(|ext| !ext.is_empty() && ext.chars().all(char::is_alphanumeric))
            .filter(|_| lower.contains('*') || lower.split_whitespace().count() > 1);
        let kind = all_of_a_kind(what);
        // Old means something else to everyone, and this is deleting.
        if let (Some((_, true)), None) = (kind, older_than_days) {
            let what = lower.replace("older ", "").replace("old ", "");
            let place = folder.map_or(String::new(), |f| format!(" in {f}"));
            let choice = |age: &str| format!("delete {what}{place} older than {age}");
            return Reply::say(t!("engine.how_old_is_old"))
                .choice(t!("engine.over_a_month"), choice(t!("engine.a_month")))
                .choice(t!("engine.over_a_year"), choice(t!("engine.a_year")));
        }
        let old_enough = |path: &Path| {
            older_than_days.is_none_or(|days| {
                let age = path.metadata().and_then(|m| m.modified()).ok();
                age.and_then(|at| at.elapsed().ok())
                    .is_some_and(|age| age.as_secs() >= days * 86_400)
            })
        };
        let files: Vec<PathBuf> = match extension {
            None if loose => std::fs::read_dir(&root)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
                .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
                .map(|entry| entry.path())
                .collect(),
            None if kind.is_some() => {
                let query = Query {
                    kind: kind.map(|(kind, _)| kind),
                    ..Query::default()
                };
                self.files_in(&root, &query, usize::MAX)
                    .into_iter()
                    .map(|h| h.path)
                    .collect()
            }
            Some(ext) => {
                let everything = self.files_in(&root, &Query::default(), usize::MAX);
                let ending = format!(".{ext}");
                everything
                    .into_iter()
                    .filter(|h| !h.is_folder)
                    .map(|h| h.path)
                    .filter(|p| p.to_string_lossy().to_lowercase().ends_with(&ending))
                    .collect()
            }
            None => match self.one_file_in(session, what, folder.map(|_| root.as_path())) {
                Ok(path) => vec![path],
                Err(reply) => return for_each(*reply, |path| format!("delete {path}")),
            },
        };
        let files: Vec<PathBuf> = files.into_iter().filter(|p| old_enough(p)).collect();
        if files.is_empty() {
            return Reply::say(t!(
                "engine.theres_nothing_like_that_in",
                root = paths::friendly(&root)
            ));
        }
        if files.iter().any(|p| self.is_the_whole_home(p)) {
            return Reply::sorry(t!("engine.thats_your_whole_home_folder_i"));
        }
        let summary = match files.as_slice() {
            [only] => t!("engine.move_to_the_trash", only = paths::friendly(only)),
            many => t!(
                "engine.move_files_from_to_the_trash",
                count = many.len(),
                root = paths::friendly(&root)
            ),
        };
        let commands = files
            .chunks(200)
            .map(|part| {
                let names: Vec<String> = part.iter().map(|p| quote(&p.to_string_lossy())).collect();
                format!("gio trash -- {}", names.join(" "))
            })
            .collect();
        let mut plan = Plan::new(summary, commands);
        // A few files go at once. More than that is worth a look first, even
        // though the trash gives them back.
        let done = match files.as_slice() {
            [only] => t!("engine.moved_to_the_trash", only = paths::friendly(only)),
            many => t!(
                "engine.moved_files_from_to_the_trash",
                count = many.len(),
                root = paths::friendly(&root)
            ),
        };
        plan = plan.with_undo(done, files.iter().map(|p| out_of_the_trash(p)).collect());
        // One that isn't called what they said is shown before it goes.
        let other_name = match files.as_slice() {
            [only] => !is_named_in(only, what),
            _ => false,
        };
        plan.show_first = other_name || files.len() > MANY_FILES;
        let mut reply = self.propose(session, plan, &mut |_| {});
        if reply.ok && (reply.asks || files.len() > 1) {
            // Names are clearer than one endless command line.
            let mut list: Vec<String> = files.iter().take(12).map(|p| paths::friendly(p)).collect();
            if files.len() > 12 {
                list.push(format!("and {} more", files.len() - 12));
            }
            reply.details = Some(list.join("\n"));
        }
        reply
    }

    fn one_file(&self, session: &Session, said: &str) -> Result<PathBuf, Box<Reply>> {
        let found = self.one_file_in(session, said, None)?;
        match self.shut_out(&found, true) {
            Some(no) => Err(Box::new(no)),
            None => Ok(found),
        }
    }

    /// The single file or folder someone means, or a question about which.
    fn one_file_in(
        &self,
        session: &Session,
        said: &str,
        root: Option<&Path>,
    ) -> Result<PathBuf, Box<Reply>> {
        let cwd = root.map_or_else(|| self.cwd(session), Path::to_path_buf);
        let direct = cwd.join(paths::expand_home(said));
        if direct.exists() {
            return Ok(direct);
        }
        // "The folder Cars" is called Cars.
        let (name, kind) = meant::without_kind(said);
        let low = said.to_lowercase();
        let is_a_file = ["file ", "document "]
            .iter()
            .any(|word| low.trim_start_matches("the ").starts_with(word));
        if name != said {
            let direct = cwd.join(paths::expand_home(name));
            if direct.is_dir() && !is_a_file || kind.is_none() && direct.is_file() {
                return Ok(direct);
            }
        }
        let said = name;
        let whole = match kind == Some(Kind::Folder) {
            true => [said, "/"].concat(),
            false => said.to_string(),
        };
        let several = match self.really_called(&whole, &cwd) {
            Real::One(path) if is_a_file && path.is_dir() => Vec::new(),
            // Only the name without its ending is right, or it was spelled in
            // another way.
            Real::One(path) if root.is_none() || path.starts_with(&cwd) => return Ok(path),
            Real::Several(all) => all,
            _ => Vec::new(),
        };
        if !several.is_empty() {
            let ask = Reply::ask_back(t!("engine.more_than_one_thing_is_called", said = said));
            let all = real_names::in_words(&several).into_iter().take(5);
            return Err(Box::new(
                all.fold(ask, |ask, path| ask.choice(path.clone(), path)),
            ));
        }
        if let Some(folder) = self
            .known_folder(&said.to_lowercase())
            .filter(|_| !is_a_file)
        {
            return Ok(folder);
        }
        let query = Query {
            words: said.split_whitespace().map(str::to_string).collect(),
            kind,
            ..Query::default()
        };
        let mut hits = self.files_in(root.unwrap_or(&self.parts.home), &query, 4);
        if is_a_file {
            hits.retain(|hit| !hit.is_folder);
        }
        if hits.is_empty() {
            hits = self.by_what_it_is(said, root);
        }
        match hits.len() {
            0 => self
                .folder_full_of(said)
                .ok_or_else(|| Box::new(Reply::missed(t!("engine.i_cant_find_2", said = said)))),
            1 => Ok(hits.remove(0).path),
            _ => {
                let ask = Reply::ask_back(t!("engine.more_than_one_thing_is_called", said = said));
                Err(Box::new(hits.iter().fold(ask, |ask, hit| {
                    let path = paths::friendly(&hit.path);
                    ask.choice(path.clone(), path)
                })))
            }
        }
    }

    /// "The iso in Downloads", "the house plan pdf": the last word is the
    /// ending, and what comes before it is in the name.
    fn by_what_it_is(&self, said: &str, root: Option<&Path>) -> Vec<Hit> {
        let low = said.to_lowercase();
        let mut words: Vec<&str> = low.split_whitespace().collect();
        let Some(ending) = words.pop().filter(|w| (2..=8).contains(&w.len())) else {
            return Vec::new();
        };
        // Everywhere is too much to go through for "the picture".
        if words.is_empty() && root.is_none() {
            return Vec::new();
        }
        let query = Query {
            words: words.into_iter().map(str::to_string).collect(),
            ..Query::default()
        };
        let mut hits = self.files_in(root.unwrap_or(&self.parts.home), &query, 500);
        hits.retain(|hit| {
            let has_it = hit
                .path
                .extension()
                .is_some_and(|own| own.to_string_lossy().eq_ignore_ascii_case(ending));
            !hit.is_folder && (has_it || kind_of(ending).is_some_and(|kind| kind.fits(&hit.path)))
        });
        hits.truncate(4);
        hits
    }

    /// "The lake pictures" are in a folder called Lake, and most of what is in
    /// it are pictures.
    fn folder_full_of(&self, said: &str) -> Option<PathBuf> {
        let (kinds, words): (Vec<&str>, Vec<&str>) = said
            .split_whitespace()
            .partition(|word| kind_of(&word.to_lowercase()).is_some());
        let kind = kind_of(&kinds.first()?.to_lowercase())?;
        let words: Vec<String> = words
            .into_iter()
            .filter(|w| !["from", "of", "the", "my", "at", "in"].contains(w))
            .map(str::to_string)
            .collect();
        if words.is_empty() {
            return None;
        }
        let query = Query {
            words,
            kind: Some(Kind::Folder),
            ..Query::default()
        };
        let full = |folder: &PathBuf| {
            let inside = std::fs::read_dir(folder).into_iter().flatten().flatten();
            let (fit, other): (Vec<_>, Vec<_>) =
                inside.map(|e| e.path()).partition(|path| kind.fits(path));
            !fit.is_empty() && fit.len() > other.len()
        };
        let mut hits = self
            .files_in(&self.parts.home, &query, 6)
            .into_iter()
            .map(|hit| hit.path)
            .filter(full);
        let first = hits.next()?;
        hits.next().is_none().then_some(first)
    }

    fn copy_file(
        &mut self,
        session: &mut Session,
        source: &Path,
        target: &Path,
        except: Option<String>,
    ) -> Reply {
        let shown = (paths::friendly(source), paths::friendly(target));
        let clash = target.is_dir()
            && source
                .file_name()
                .is_some_and(|name| target.join(name).exists());
        let mut summary = t!("engine.copy_to", source = shown.0, target = shown.1);
        let command = match &except {
            Some(name) => {
                summary.push_str(&format!(", leaving out {name}"));
                format!(
                    "rsync -a --exclude {} {} {}/",
                    quote(name),
                    quote(&source.to_string_lossy()),
                    quote(&target.to_string_lossy())
                )
            }
            None => format!(
                "cp -a -- {} {}",
                quote(&source.to_string_lossy()),
                quote(&target.to_string_lossy())
            ),
        };
        let mut plan = Plan::new(summary.clone(), vec![command]);
        // A copy to a place where nothing was is taken back by
        // throwing the copy away.
        let copy = match (target.is_dir(), source.file_name()) {
            (true, Some(name)) => target.join(name),
            _ => target.to_path_buf(),
        };
        if except.is_none() && !copy.exists() {
            plan = plan.with_undo(
                t!(
                    "engine.copied_to",
                    shown = shown.0,
                    copy = paths::friendly(&copy)
                ),
                vec![format!(
                    "if [ -e {0} ]; then gio trash -- {0}; fi",
                    quote(&copy.to_string_lossy())
                )],
            );
        }
        if clash {
            summary.push_str(
                ". There's already one there, and files with the same name will be replaced. Go on",
            );
        }
        plan.summary = summary;
        self.propose(session, plan, &mut |_| {})
    }

    fn destination(&self, session: &Session, said: &str) -> PathBuf {
        let low = said.to_lowercase();
        // Not made yet, and still a place everyone knows.
        let usual = [
            "documents",
            "downloads",
            "desktop",
            "pictures",
            "music",
            "videos",
        ];
        if usual.contains(&low.as_str()) && self.known_folder(&low).is_none() {
            let name = low[..1].to_uppercase() + &low[1..];
            if let Err(e) = std::fs::create_dir(self.parts.home.join(&name)) {
                self.log("WARN", &format!("couldn't make {name}: {e}"));
            }
        }
        self.known_folder(&low)
            .unwrap_or_else(|| self.cwd(session).join(paths::expand_home(said)))
    }

    pub(super) fn update_files(&mut self) -> Result<usize, String> {
        let roots: Vec<PathBuf> = self
            .settings
            .files
            .indexed_folders
            .iter()
            .map(|f| paths::expand_home(f))
            .collect();
        self.has_to_read = false;
        let closed = self.closed_ones();
        match self.parts.files.as_mut() {
            Some(index) => {
                index.update_outside(&roots, &closed)?;
                Ok(index.len())
            }
            None => Err("the file index isn't available".to_string()),
        }
    }

    // -- memory -----------------------------------------------------------

    pub(super) fn learn(&mut self, session: &mut Session, lesson: Lesson) -> Reply {
        let care = lesson.care();
        if !matches!(care, Care::Never) {
            let ask = self.ask_to_write(session, || Later::Learn(lesson.clone()));
            if let Some(ask) = ask {
                return ask;
            }
        }
        match care {
            Care::Keep => {
                if let Some((name, whose)) = self.learned.unclear(&lesson) {
                    session.pending = Some(Pending::AnotherOne(lesson));
                    return Reply {
                        asks: true,
                        ..Reply::say(t!("engine.is_another", name = name, whose = whose))
                    }
                    .choice(t!("engine.yes_another"), "yes")
                    .choice(t!("engine.no_the_same"), "no");
                }
                self.keep_lesson(lesson, false)
            }
            Care::Never => {
                // It was said, so it is in the chat already. Take it out.
                let _ = self.erase_from_chats(&lesson);
                Reply::sorry(t!("engine.i_dont_keep_passwords_keys_or"))
            }
            Care::Ask => {
                session.pending = Some(Pending::Learn(lesson));
                Reply::ask(t!("engine.thats_personal_should_i_remember_it"), "yes")
            }
        }
    }

    pub(super) fn keep_lesson(&mut self, lesson: Lesson, another: bool) -> Reply {
        let said = match &lesson {
            Lesson::CallMe(name) => t!("engine.nice_to_meet_you", name = name),
            Lesson::Brief(true) => t!("engine.short_it_is").to_string(),
            Lesson::Brief(false) => t!("engine.okay_ill_say_more").to_string(),
            Lesson::Means { word, app } => t!("engine.got_it_means", word = word, app = app),
            Lesson::Hush(topic) => t!(
                "engine.i_wont_bring_up_any_more",
                in_words = topic.in_words()
            ),
            Lesson::Wants { said, .. } => t!("engine.got_it_i_know_what_means", said = said),
            Lesson::NotThat { .. } => lesson.describe(),
            Lesson::Note(_) => format!("{} {}", lesson.describe(), voice::will_remember()),
        };
        match self.learned.add(lesson, another, &self.parts.memory) {
            Ok(KeptAs::New) => Reply::say(said),
            Ok(KeptAs::Same) => Reply::say(voice::knew_that()),
            Ok(KeptAs::Changed(old)) => Reply::say(format!("{said} {old}")),
            Ok(KeptAs::Corrected(old)) => {
                Reply::say(t!("engine.i_had_it_as", said = said, old = old))
            }
            Ok(KeptAs::Over(old)) => Reply::say(t!("engine.noted", old = old)),
            Err(e) => Reply::sorry(t!("engine.i_couldnt_keep_that", e = e)),
        }
    }

    fn what_you_know(&self) -> Reply {
        let shortcuts = self.shortcuts_in_words();
        if self.learned.is_empty() && shortcuts.is_empty() {
            return Reply::say(t!("engine.only_what_weve_said_in_our"));
        }
        let ways = self.learned.ways().len() + self.titles_they_gave().len();
        let mut lines = self.learned.list();
        if ways > 0 {
            lines.push(match ways {
                1 => t!("engine.one_way_you_say_things").to_string(),
                some => t!("engine.ways_you_say_things", some = some),
            });
        }
        if !shortcuts.is_empty() {
            lines.push(t!("shortcuts.yours", all = shortcuts.join("; ")));
        }
        let mut reply = Reply::say(t!("engine.this_is_what_i_know_about"));
        reply.about_them = true;
        let reply = reply.details(lines.join("\n"));
        let reply = match ways {
            0 => reply,
            _ => reply.choice(t!("engine.how_i_say_things"), meant::SHOW_WAYS),
        };
        reply.choice(t!("engine.forget_everything"), "forget everything about me")
    }

    fn forget(&mut self, session: &mut Session, words: &str) -> Reply {
        if words.is_empty() {
            session.pending = Some(Pending::ForgetEverything);
            return Reply::ask(t!("engine.forget_everything_youve_told_me_about"), "yes");
        }
        self.forget_matching(session, words)
    }

    /// Just that phrase or just that fact goes at once. Of several they see
    /// first which ones that are, and with nothing to go by nothing goes.
    pub(super) fn forget_matching(&mut self, session: &mut Session, words: &str) -> Reply {
        if !Learned::says_what(words) {
            return Reply::ask_back(t!("engine.forget_what"));
        }
        let is_exact = self.learned.has_just_that(words);
        let own: Vec<(String, String)> = self
            .own_words_for(words, is_exact)
            .iter()
            .map(|todo| {
                let words = shortcuts::words_of(todo).to_string();
                (shortcuts::line_of(todo), words)
            })
            .collect();
        let is_exact = is_exact || self.has_own_words(words);
        let learned = match is_exact && !self.learned.has_just_that(words) {
            true => Vec::new(),
            false => self.learned.would_go(words),
        };
        let all = [own, learned].concat();
        if all.len() == 1 || is_exact && !all.is_empty() {
            return self.forget_these(words);
        }
        // Each has a button of its own, and what stands on it is only about it.
        let buttons = |mut reply: Reply, all: &[(String, String)]| {
            for (_, exact) in all.iter().take(MOST_ON_BUTTONS) {
                let say = format!("forget \"{exact}\"");
                reply = reply.choice(shorten(exact, 40), &say);
            }
            reply.about_them = true;
            reply
        };
        if all.is_empty() {
            let near = self.learned.comes_near(words, MOST_ON_BUTTONS);
            let none = t!("engine.you_havent_told_me_anything_about", words = words);
            if near.is_empty() {
                return Reply::say(none);
            }
            let says = [&none, " ", t!("engine.these_come_near")].concat();
            return buttons(Reply::missed(says), &near);
        }
        session.pending = Some(Pending::ForgetThese(words.to_string()));
        let list = all.iter().map(|(line, _)| format!("- {line}"));
        let list = list.collect::<Vec<_>>().join("\n");
        let asks = t!("engine.these_would_go", many = all.len(), list = list);
        let asks = Reply::ask_back(asks).choice(t!("engine.all_of_them"), "yes");
        buttons(asks, &all).choice(t!("reply.no"), "no")
    }

    fn has_own_words(&self, words: &str) -> bool {
        let words = shortcuts::key(&words.replace('"', ""));
        let is_it = |todo: &Todo| shortcuts::key(shortcuts::words_of(todo)) == words;
        self.shortcuts().iter().any(is_it)
    }

    /// What they set up by hand for these words: just that where there is one,
    /// and else each that has all of the words in it.
    fn own_words_for(&self, words: &str, only_exact: bool) -> Vec<Todo> {
        let exact = shortcuts::key(&words.replace('"', ""));
        let is_it = |todo: &Todo| shortcuts::key(shortcuts::words_of(todo)) == exact;
        let mut all = self.shortcuts();
        match only_exact || all.iter().any(is_it) {
            true => all.retain(is_it),
            false => all.retain(|todo| Learned::has_all(words, &shortcuts::line_of(todo))),
        }
        all
    }

    /// All that goes with these words.
    fn forget_these(&mut self, words: &str) -> Reply {
        let is_exact = self.learned.has_just_that(words);
        let only_own = self.has_own_words(words) && !is_exact;
        let own = self.own_words_for(words, is_exact);
        let dropped = (!own.is_empty()).then(|| self.drop_shortcuts(own));
        if only_own || self.learned.would_go(words).is_empty() {
            return dropped.unwrap_or_else(|| Reply::say(voice::forgotten()));
        }
        let gone = self.learned.forget(words, &self.parts.memory);
        let reply = self.told_it_is_forgotten(gone);
        match dropped {
            Some(first) => first.and_then(reply),
            None => reply,
        }
    }

    fn told_it_is_forgotten(&mut self, gone: Result<Vec<Lesson>, String>) -> Reply {
        match gone {
            Ok(gone) => {
                // They leave the old chats too, and where that failed it's said.
                let is_in_chats = gone.iter().any(|one| matches!(one, Lesson::Note(_)));
                let trouble = gone
                    .iter()
                    .filter_map(|lesson| self.erase_from_chats(lesson).err())
                    .next_back();
                // A phrase is named, since it is theirs to say again. What they
                // told about themselves is gone, also from what he says now.
                let phrases: Vec<String> = gone
                    .iter()
                    .filter(|one| one.is_a_way().is_some() && !one.said().is_empty())
                    .map(|one| format!("\"{}\"", one.said()))
                    .collect();
                let facts = gone.iter().filter(|one| one.is_a_way().is_none()).count();
                Reply::say(match (trouble, facts, phrases.len()) {
                    (Some(e), ..) => t!("voice.forgotten_only_here", e = e),
                    (None, 0, 1..=5) => {
                        t!("engine.no_special_meaning", all = phrases.join(", "))
                    }
                    (None, ..) if is_in_chats => voice::forgotten().to_string(),
                    (None, ..) => t!("voice.forgotten_here").to_string(),
                })
            }
            Err(e) => Reply::sorry(t!("engine.i_couldnt_do_that", e = e)),
        }
    }

    /// Boxes were emptied on the disk, so nothing of them stays in mind.
    fn start_over_with(&mut self, session: &mut Session, went: &[boxes::Kind]) {
        use boxes::Kind;
        if went.is_empty() {
            return;
        }
        self.just_emptied = true;
        let has = |kind| went.contains(&kind);
        if has(Kind::Chats) {
            self.conversation = self.parts.memory.get_or_create_active_conversation().ok();
            self.turns.clear();
            self.deeds.clear();
            self.last_answer = None;
            self.brain.forget_answers();
            *session = Session::in_folder(session.start.take());
        }
        if has(Kind::Chats) || has(Kind::Commands) {
            self.search = SemanticSearchService::new();
        }
        if has(Kind::Commands) {
            // It would go on writing to a file that nobody sees any more.
            if self.parts.log.take().is_some() {
                self.parts.log = RuntimeLogCapture::new();
            }
            self.seen.clear();
        }
        if has(Kind::HowTheyTalk) || has(Kind::AboutThem) {
            self.learned = Learned::load(&self.parts.memory);
        }
        if has(Kind::Frustrations) {
            self.frustrations = Frustrations::at(self.parts.memory.path());
            (self.shaky, self.went_wrong) = (None, None);
        }
        if has(Kind::Settings) {
            self.settings = Settings::load().unwrap_or_default();
            self.has_to_read = false;
            self.thinks_by_the_settings();
            self.parts.files = FileIndex::open_default().ok();
        }
        if has(Kind::Settings) || has(Kind::CloudKey) {
            self.brain.cloud = None;
        }
    }

    /// Forgetting a fact means the chats that mention it lose it too, or
    /// search would bring it straight back.
    ///
    /// Out: what went wrong, if anything did. The rest is cleaned all the same.
    fn erase_from_chats(&mut self, lesson: &Lesson) -> Result<(), String> {
        let Lesson::Note(text) = lesson else {
            return Ok(());
        };
        let mut trouble = Ok(());
        for wording in [text.clone(), lesson.describe()] {
            let wording = wording.trim_end_matches('.');
            let erased = self
                .parts
                .memory
                .erase_text(wording)
                .map_err(|e| e.to_string())
                .and_then(|()| chat_indexer::erase_text(wording))
                .and_then(|()| self.what_he_read().forget_text(wording).map(|_| ()))
                .and_then(|()| stores::scrub_records(wording).map_err(|e| e.to_string()));
            if let Err(e) = erased {
                self.log("WARN", &format!("old chats not cleaned: {e}"));
                trouble = Err(e);
            }
            let lower = wording.to_lowercase();
            let inside = as_in_json(&lower);
            // What stood under an answer goes along with the next question.
            let says_it = |turn: &Turn| {
                let things = serde_json::to_string(&turn.things).unwrap_or_default();
                turn.text.to_lowercase().contains(&lower) || things.to_lowercase().contains(&inside)
            };
            self.turns.retain(|turn| !says_it(turn));
            for turn in &mut self.turns {
                turn.as_read.take_if(|read| read.has(&lower));
            }
        }
        trouble
    }

    pub(super) fn set_voice(&mut self, change: impl Fn(&mut VoiceSettings), said: &str) -> Reply {
        change(&mut self.settings.voice);
        match self.settings.save() {
            Ok(()) => Reply::say(said),
            Err(e) => Reply::sorry(t!(
                "engine.i_couldnt_save_that_for_next",
                said = said,
                e = e
            )),
        }
    }

    /// What the user means by "the output": the newest command that printed
    /// something.
    fn terminal_evidence(&self) -> Vec<Evidence> {
        self.commands_that_ran()
            .iter()
            .rev()
            .filter(|record| record.place == journal::Place::Terminal)
            .find(|record| !record.stdout_tail.trim().is_empty())
            .map(Evidence::command)
            .into_iter()
            .collect()
    }

    fn set_showing(&mut self, how: Showing) -> Reply {
        let mut settings = self.settings.clone();
        settings.commands.show = how;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        self.ran.borrow_mut().clear();
        Reply::say(voice::showing(how))
    }

    fn what_i_ran(&self) -> Reply {
        let ran = self.ran.borrow();
        if ran.is_empty() {
            return Reply::say(t!("engine.nothing_i_had_that_one_in"));
        }
        Reply::say(t!("engine.this_is_what_did_it")).details(ran.join("\n"))
    }

    /// The commands behind an answer, shown or hidden the way the user likes.
    fn show_or_hide_commands(&self, session: &Session, mut reply: Reply) -> Reply {
        let ran = self.ran.borrow();
        match self.settings.commands.show {
            Showing::Asked => {}
            Showing::Always if ran.is_empty() => {}
            Showing::Always => {
                let ran = format!("Ran:\n{}", last_or_first(&ran.join("\n"), 12));
                reply.details = Some(match reply.details {
                    Some(details) => format!("{details}\n\n{ran}"),
                    None => ran,
                });
            }
            Showing::Never => {
                // What can't be undone is always shown in full, and so is what
                // nobody can put in words.
                let plan = match &session.pending {
                    Some(Pending::Plan(plan)) => Some(plan),
                    Some(Pending::Job(job)) => job.waiting(),
                    _ => None,
                };
                let rating = plan.map(Plan::assess);
                let harmless = rating
                    .as_ref()
                    .is_some_and(|r| !r.is_destructive() && !r.unsure);
                if let Some(rating) = rating.filter(|_| reply.asks && harmless) {
                    reply.text.push_str(&in_plain_words(&rating));
                }
                reply.details = match reply.details {
                    Some(_) if reply.asks && harmless => None,
                    Some(details) => without_commands(&details),
                    None => None,
                };
            }
        }
        reply
    }

    fn approve(&mut self, kind: Approval, on: bool) -> Reply {
        let mut settings = self.settings.clone();
        let approved = &mut settings.commands.approved;
        match kind {
            Approval::Files => approved.files = on,
            Approval::Settings => approved.settings = on,
            Approval::Changes => (approved.files, approved.settings) = (on, on),
            Approval::Deletes => approved.deletes = on,
            Approval::ForGood => approved.for_good = on,
        }
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        let (text, back) = match (kind, on) {
            (Approval::Files, true) => (
                t!("engine.ill_change_files_without"),
                "ask before you change files",
            ),
            (Approval::Settings, true) => (
                t!("engine.ill_change_settings_without"),
                "ask before you change settings",
            ),
            (Approval::Files, false) => {
                return Reply::say(t!("engine.ill_ask_before_i_change_files"))
            }
            (Approval::Settings, false) => {
                return Reply::say(t!("engine.ill_ask_before_i_change_settings"))
            }
            (Approval::Changes, true) => (
                t!("engine.ill_change_files_and_settings_without"),
                "ask before you change things",
            ),
            (Approval::Deletes, true) => (
                t!("engine.ill_delete_without_asking_it_can"),
                "ask before you delete",
            ),
            (Approval::ForGood, true) => (
                t!("engine.i_wont_ask_any_more_before"),
                "ask before what can't come back",
            ),
            (Approval::Changes, false) => {
                return Reply::say(t!("engine.ill_ask_before_i_change_something"))
            }
            (Approval::Deletes, false) => return Reply::say(t!("engine.ill_ask_before_i_delete")),
            (Approval::ForGood, false) => {
                return Reply::say(t!("engine.ill_always_ask_before_something_that"))
            }
        };
        Reply::say(text).choice(t!("engine.take_that_back"), back)
    }

    fn set_typos(&mut self, how: Typos) -> Reply {
        let mut settings = self.settings.clone();
        settings.commands.typos = how;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        Reply::say(match how {
            Typos::Ask => t!("engine.ill_show_you_the_right_command"),
            Typos::Looks => {
                t!("engine.a_mistyped_command_that_only_looks")
            }
            Typos::Always => {
                t!("engine.ill_put_a_mistyped_command_right")
            }
        })
    }

    fn set_asking(&mut self, how: Asking) -> Reply {
        let mut settings = self.settings.clone();
        settings.commands.ask = how;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        Reply::say(voice::asking(how))
    }

    pub(super) fn set_mode(
        &mut self,
        session: &mut Session,
        mode: AiMode,
        progress: OnProgress,
    ) -> Reply {
        if mode != AiMode::Local && self.brain.cloud.is_none() {
            let what_for = KeyFor::Model(mode);
            return match keys::cloud_key() {
                Some(key) => self.start_cloud_model(session, what_for, &Secret::new(key), progress),
                None => self.ask_for_key(session, what_for),
            };
        }
        self.now_in(mode)
    }

    /// One question for the cloud, because they said so.
    fn ask_the_cloud(
        &mut self,
        session: &mut Session,
        question: Option<String>,
        progress: OnProgress,
    ) -> Reply {
        let before = || {
            let mut said = self.turns.iter().rev().filter(|t| t.role == "user");
            said.nth(1).map(|turn| turn.text.clone())
        };
        let Some(question) = question.or_else(before) else {
            return Reply::ask_back(t!("engine.what_should_i_ask_it"));
        };
        if self.brain.cloud.is_none() {
            return Reply::ask_back(t!("engine.that_would_go_to_a_model"))
                .choice(t!("engine.connect_one"), "use the cloud")
                .choice(t!("engine.you_answer_it"), question);
        }
        let host = self.brain.cloud.as_ref().map(|c| c.host().to_string());
        let about_a_text = self.reads_for.as_deref() == Some(question.as_str());
        self.brain.cloud_this_time = true;
        let mut reply = self.same_again(session, &question, progress);
        self.brain.cloud_this_time = false;
        // What left the computer stands right below what came back.
        if let (Source::Cloud(_), Some(host), true) = (&reply.source, host, reply.ok) {
            reply.credit = Some(match about_a_text {
                true => t!("way_out.sent_the_text", host = host),
                false => t!("way_out.sent_the_chat", host = host),
            });
        }
        reply
    }

    pub(super) fn thinks_by_the_settings(&mut self) {
        self.brain.mode = self.settings.ai.mode;
        self.brain.thinking = self.settings.ai.thinking;
        self.brain.share_personal = self.settings.cloud.share_personal_context;
        self.brain.asks_first = self.settings.cloud.ask_first;
        self.brain.takes_over = self.settings.cloud.local_takes_over;
        self.brain.tries_the_cloud_again();
    }

    /// Think here or in the cloud from now on.
    pub(super) fn now_in(&mut self, mode: AiMode) -> Reply {
        self.settings.ai.mode = mode;
        self.brain.mode = mode;
        self.brain.tries_the_cloud_again();
        if let Err(e) = self.settings.save() {
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        match self
            .brain
            .local
            .clone()
            .filter(|_| self.brain.thinks_there())
        {
            // It would only take up memory.
            Some(local) => drop(std::thread::spawn(move || local.forget())),
            None => self.get_ready(),
        }
        let host = self
            .brain
            .cloud
            .as_ref()
            .map(|c| c.host().to_string())
            .unwrap_or_default();
        let stays = t!("engine.what_i_know_about_you_stays");
        match mode {
            AiMode::Local => {
                let mut reply = Reply::say(t!("engine.local_only_nothing_you_say_leaves"));
                if self.settings.voice.speak && self.cloud_voice().is_some() {
                    reply
                        .text
                        .push_str(t!("engine.my_voice_is_still_from_there"));
                    reply = reply.choice(
                        t!("cloud_voice.back_to_the_local_voice"),
                        "use the local voice",
                    );
                }
                reply
            }
            AiMode::Cloud => Reply::say(t!(
                "engine.i_think_in_the_cloud_now",
                host = host,
                goes = match self.settings.cloud.ask_first {
                    true => stays,
                    false => t!("goes_along.what_goes"),
                }
            ))
            .choice(t!("engine.only_when_you_get_stuck"), "local first")
            .choice(t!("engine.back_to_local"), "local only"),
            AiMode::Auto => Reply::say(t!(
                "engine.i_think_on_this_computer_and",
                host = host,
                stays = stays
            ))
            .choice(t!("engine.back_to_local"), "local only"),
        }
    }

    fn what_was_sent(&self) -> Reply {
        let sent = self.brain.gate.history();
        if sent.is_empty() {
            return Reply::say(t!("engine.nothing_no_question_of_yours_has"));
        }
        let lines: Vec<String> = sent
            .iter()
            .rev()
            .take(8)
            .map(|entry| {
                let when = chrono::DateTime::from_timestamp_millis(entry.time_utc_ms)
                    .map(|t| {
                        t.with_timezone(&chrono::Local)
                            .format(&said_at::by_the_clock("%b %-d, %-I:%M %p"))
                            .to_string()
                    })
                    .unwrap_or_default();
                let question = entry.text.rsplit("[user]\n").next().unwrap_or(&entry.text);
                let question = question.strip_prefix(ALOUD).unwrap_or(question);
                let with = if entry.included.is_empty() {
                    String::new()
                } else {
                    format!("\n   with {}", entry.included.join(", "))
                };
                format!(
                    "{when}  {}  {}{with}",
                    entry.host,
                    shorten(&question.replace('\n', " "), 90)
                )
            })
            .collect();
        let aloud = sent.iter().filter(|e| e.text.starts_with(ALOUD)).count();
        let count = |n: usize, what: &str| match n {
            0 => None,
            1 => Some(format!("1 {what}")),
            n => Some(format!("{n} {what}s")),
        };
        let what: Vec<String> = [
            count(sent.len() - aloud, "question"),
            count(aloud, "answer that I said with the cloud voice"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let what = what.join(" and ").replace(
            "answer that I said with the cloud voices",
            "answers that I said with the cloud voice",
        );
        Reply::say(t!("engine.this_left_the_computer_the_newest", what = what))
            .details(lines.join("\n"))
            .evidence(vec![paths::friendly(
                &stores::at("logs").join("cloud.jsonl"),
            )])
    }

    // -- talking ----------------------------------------------------------

    /// What the canon has on a question that none of its facts match exactly.
    pub(super) fn about(&self, text: &str) -> Option<About> {
        let settings = self.parts.memory.load_character_settings().ok()?;
        let character = self.characters.get(&settings.active_character)?;
        about::read(
            text,
            &self.canon,
            character.character_canon(),
            &self.settings,
        )
    }

    /// What is written about TalkOS and about him, where the question is one of
    /// those that stand there word for word.
    pub(super) fn canon_answer(&self, text: &str) -> Option<String> {
        let settings = self.parts.memory.load_character_settings().ok()?;
        let character = self.characters.get(&settings.active_character)?;
        let name = character.name().to_lowercase();
        let low = text.to_lowercase().replace(',', " ");
        let low = low.trim_end_matches(['?', '!', '.', ' ']).trim();
        // "Paco, who are you?"
        let bare = low
            .strip_prefix(&format!("{name} "))
            .or_else(|| low.strip_suffix(&format!(" {name}")))
            .map_or(low, str::trim);
        let canon = character.character_canon();
        // To the project it asks about TalkOS. To someone who talks to him it
        // asks about him.
        if bare == "who are you" {
            return self.canon.resolve("tell me who you are", canon);
        }
        let whole = self.canon.resolve(text, canon);
        whole.or_else(|| self.canon.resolve(bare, canon))
    }

    pub(super) fn canon_for(&self, text: &str) -> Option<String> {
        match self.about(text)? {
            About::Known(facts) | About::WithCanon(facts) => Some(facts),
        }
    }

    pub(super) fn about_their_data(&self, asked: (my_data::What, my_data::Wants)) -> String {
        let chats = self.parts.memory.list_conversations(usize::MAX >> 1);
        my_data::answer(
            asked,
            &my_data::Now {
                settings: &self.settings,
                sees_the_terminal: self.sees_the_terminal(),
                commands: self.commands_that_ran().len(),
                chats: chats.map_or(0, |all| {
                    all.iter().filter(|chat| chat.message_count > 0).count()
                }),
                facts: self.learned.list().len(),
                ways: self.learned.ways().len(),
                changes: self.parts.undo.all().iter().filter(|c| !c.undone).count(),
                plans: self.plans().len(),
            },
        )
    }

    /// How this desktop writes the time, for the times beside messages.
    pub fn look_at_the_clock(&mut self) {
        let format = self.look_up("gsettings get org.gnome.desktop.interface clock-format");
        self.counts_to_24 = format.stdout.contains("24h");
        said_at::count_to_24(self.counts_to_24);
    }

    /// Let the model read what every question starts with, so the first one
    /// doesn't have to wait for that.
    pub fn get_ready(&self) {
        if let Some(read) = self.reads_ahead() {
            std::thread::spawn(read);
        }
    }

    /// The same after a chat, for the one here that has read a lot by then.
    pub(super) fn get_ready_again(&self) {
        let local = self.brain.local.clone().filter(|_| self.has_tools_here());
        if let Some(local) = local {
            let opening = self.opening_with_tools();
            std::thread::spawn(move || runner::quietly(|| local.prepare_again(opening)));
        }
    }

    /// The same as something to do, for whoever wants to wait for it.
    pub(super) fn reads_ahead(&self) -> Option<impl FnOnce() + Send + 'static> {
        let local = self.brain.local.clone()?;
        if self.brain.mode == AiMode::Cloud {
            return None;
        }
        let request = match self.has_tools_here() {
            true => self.opening_with_tools(),
            false => self.brain.opening(Task::Chat, self.how_to_talk()),
        };
        // It gives way to whoever types. What it has read until then stays
        // read, and in the next quiet moment it goes on from there.
        const TRIES: usize = 20;
        Some(move || {
            for _ in 0..TRIES {
                let interrupted = runner::quietly(|| {
                    local.prepare(request.clone());
                    runner::gives_way()
                });
                if !interrupted {
                    break;
                }
                std::thread::sleep(Duration::from_secs(5));
            }
        })
    }

    pub(super) fn persona(&self) -> String {
        let settings = self
            .parts
            .memory
            .load_character_settings()
            .unwrap_or_default();
        match self.characters.get(&settings.active_character) {
            Some(character) => {
                // Small models lose track of who is who, and of what they can
                // do, unless it is said outright.
                let name = character.name();
                let user = self
                    .learned
                    .name()
                    .filter(|_| self.brain.keeps_it_here())
                    .map_or("the user".to_string(), |n| format!("the user, {n}"));
                t!(
                    "engine.you_are_the_person_writing_to",
                    build = PromptBuilder::new(character.as_ref(), &settings)
                        .with_character(self.settings.paco.character)
                        .build(),
                    name = name,
                    user = user
                )
            }
            None => String::new(),
        }
    }

    /// Without a model there was no answer. What would bring one is offered.
    fn offer_the_model(&mut self, session: &mut Session, asked: &str, reply: Reply) -> Reply {
        let down = self
            .brain
            .still_down
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if reply.ok || reply.asks {
            return reply;
        }
        match down {
            Some(StillDown::NeedsPassword(trouble)) => {
                let verb = if trouble == Trouble::Stuck {
                    "restart"
                } else {
                    "start"
                };
                let command = format!("sudo systemctl {verb} ollama");
                let plan = Plan::new(t!("engine.start_it_again"), vec![command]);
                let text = t!(
                    "engine.should_i_it_that_needs_your",
                    trouble = StillDown::NeedsPassword(trouble),
                    verb = verb
                );
                session.pending = Some(Pending::Then(plan.clone(), asked.to_string()));
                ask_permission(text, &plan, &self.here(session))
            }
            Some(StillDown::Missing) if reply.choices.is_empty() && !self.download.is_going() => {
                reply.choice(t!("engine.get_a_model"), "get a model")
            }
            _ => reply,
        }
    }

    /// The question with the conversation before it, newest first as far as it
    /// fits. What is theirs is only in there when it `stays` here.
    pub(super) fn with_what_was_said(
        &self,
        system: &str,
        extra: &str,
        text: &str,
        stays: bool,
    ) -> Vec<LlmChatMessage> {
        let mut budget = self
            .brain
            .chat_budget()
            .saturating_sub(tokens(system) + tokens(extra) + tokens(text));
        let mut messages = Vec::new();
        // The question that comes before it names what is said in there.
        let private = self.is_private();
        for turn in self.turns.iter().rev().skip(1) {
            // Only what was said to the cloud itself is known over there.
            if !stays && !private && (turn.private || turn.stayed && !self.brain.share_personal) {
                continue;
            }
            let said = match &turn.sent {
                Some(sent) if stays => sent,
                _ => &turn.text,
            };
            let mut said = said.clone();
            let mut cost = tokens(&said) + 4;
            if cost > budget {
                // Without the last two "make it shorter" has nothing to go on,
                // so of those at least the beginning stays.
                if messages.len() >= 2 || budget < LEAST_OF_A_TURN {
                    break;
                }
                let room = match messages.is_empty() {
                    true => budget * 4 / 5,
                    false => budget,
                };
                said = shorten(&said, said.chars().count() * room / cost);
                cost = room;
            }
            budget -= cost;
            messages.push(match turn.role {
                "summary" => LlmChatMessage::new(
                    "system",
                    format!("Earlier in this conversation:\n{}", turn.text),
                ),
                role => LlmChatMessage::new(role, said.clone()),
            });
        }
        messages.push(LlmChatMessage::new("system", system));
        messages.reverse();
        let put = format!("[Only for you, they didn't write this]\n{extra}[They write]\n{text}");
        messages.push(LlmChatMessage::new("user", put));
        messages
    }

    /// The whole chat and the skills at hand. What he then says he did is
    /// still held against what happened.
    pub(super) fn converse_about(
        &mut self,
        session: &mut Session,
        text: &str,
        about: Option<About>,
        progress: OnProgress,
    ) -> Reply {
        let mut facts = String::new();
        // Which of Paco's skills a line sounds like isn't put in front of it. Two
        // words in common say little, and a model takes a hint for the question.
        // It can ask for the list itself.
        facts.push_str(&same_name::for_prompt(text).unwrap_or_default());
        if let Some(About::Known(canon) | About::WithCanon(canon)) = &about {
            facts.push_str(&t!("tools.canon", facts = canon));
        }
        self.about_himself = about.is_some();
        self.on_pages.clear();
        self.pages_before = self.looked_up_here();
        facts.extend(self.the_page_from_before());
        self.looked_in_vain = false;
        self.told_of_a_year = false;
        self.told_of_that = false;
        self.brain.thinks_this_time = false;
        let reply = self.converse(session, text, &facts, progress);
        self.asked_in_talk = reply
            .text
            .trim_end()
            .ends_with('?')
            .then_some(self.asked_so_far);
        if !reply.ok || reply.asks {
            return reply;
        }
        let of_the_key = about.is_some_and(|about| about.is_first("what is a web search key"));
        let offers = of_the_key && !self.searches_the_web();
        self.with_what_was_found(reply, text).choice_if(
            offers,
            t!("web_search.add_it"),
            "add a web search key",
        )
    }

    pub(super) fn finish_answer(
        &mut self,
        session: &mut Session,
        question: Question,
        agreed: bool,
        private: bool,
        progress: OnProgress,
    ) -> Reply {
        let result = self.brain.ask(&question, agreed, &mut |piece| {
            progress(Progress::Text(piece.replace("**", "")))
        });
        match result {
            Ok(answer) => {
                let evidence = if private {
                    question
                        .carries
                        .personal()
                        .into_iter()
                        .map(|p| p.0)
                        .collect()
                } else {
                    Vec::new()
                };
                Reply {
                    source: answer.source,
                    took_ms: answer.took_ms,
                    ..Reply::say(not_to_himself(&answer.text))
                }
                .evidence(evidence)
            }
            Err(NoAnswer::NeedsConsent(items)) => self.ask_to_send(session, question, items),
            Err(NoAnswer::Unavailable(_)) if self.download.is_going() => {
                Reply::sorry(t!("engine.i_can_talk_that_through_once"))
                    .choice(t!("engine.how_far_is_it"), "how is the download?")
            }
            Err(NoAnswer::Unavailable(why)) => {
                Reply::sorry(t!("engine.i_can_still_open_things_find", why = why))
                    .choice(t!("engine.what_can_you_do_2"), "help")
                    .choice(t!("engine.get_a_model"), "get a model")
            }
        }
    }

    pub(super) fn log(&self, level: &str, message: &str) {
        // Even an error can repeat what was said.
        if self.is_private() {
            return;
        }
        if let Some(log) = &self.parts.log {
            log.log_event(level, message);
        }
    }
}

// ---------------------------------------------------------------------------
// Small things
// ---------------------------------------------------------------------------

/// Nothing was done, and the question stays open.
fn ask_again(session: &mut Session, pending: Pending) -> Reply {
    // The question says what the key is for, and its box stays open.
    if let Pending::Key(of) = &pending {
        let box_says = match of {
            KeyFor::Search => t!("web_search.paste_your_key"),
            _ => t!("cloud_voice.paste_your_key"),
        };
        session.pending = Some(pending);
        return Reply {
            asks: true,
            secret: Some(box_says.to_string()),
            choices: session.choices.clone(),
            ..Reply::say(session.question.clone())
        };
    }
    let pending_is_a_name = !matches!(
        pending,
        Pending::Remove(..) | Pending::Plan(_) | Pending::Power(_)
    ) && session.choices.iter().all(|c| c.say != "yes");
    session.pending = Some(pending);
    let start = match pending_is_a_name {
        true => t!("engine.was_that_a_name"),
        false => t!("engine.was_that_a_yes"),
    };
    // Said twice, the question is still there only once.
    let question = session.question.strip_prefix(start).map(str::trim_start);
    let question = question.unwrap_or(&session.question);
    let mut reply = Reply::ask([start, question].join(" "), "yes");
    reply.choices = session.choices.clone();
    reply
}

/// A question with a button for each answer. Pressing its number is enough.
/// The folder a command starts in, and whose home it is.
pub(super) struct Here {
    folder: PathBuf,
    home: PathBuf,
}

pub(super) fn ask_permission(text: impl Into<String>, plan: &Plan, here: &Here) -> Reply {
    let mut reply = Reply::ask(text, "yes");
    if let Some(allowed) = may_go_unasked(plan, here) {
        // An update is several of them, and what is covered is said after it.
        let label = match snapshots::is_an_update(plan) {
            true => t!("engine.yes_always").to_string(),
            false => t!(
                "engine.yes_and_dont_ask_again_for",
                allowed = in_words(&allowed)
            ),
        };
        reply.choices.insert(1, Choice::new(label, "always"));
    }
    reply
}

/// What "don't ask again" would allow, where it means something. A setup that
/// runs once and a step a model came up with won't come back word for word, so
/// there it is no choice. A program nobody asked for is a question every time.
pub(super) fn may_go_unasked(plan: &Plan, here: &Here) -> Option<BTreeSet<Allowed>> {
    let by_kind = |all: &BTreeSet<Allowed>| all.iter().all(|a| matches!(a, Allowed::Kind(_)));
    // What it covers is looked at again each time, with the copy in mind.
    let place = Spot {
        folder: &here.folder,
        home: &here.home,
        kept: true,
    };
    always::meaning(&plan.commands, plan.author(), &place).filter(|all| {
        !plan.over_the_floor && !plan.raised && !plan.own_idea && (plan.typed || by_kind(all))
    })
}

fn in_words(allowed: &BTreeSet<Allowed>) -> String {
    let mut kinds: Vec<String> = allowed.iter().map(Allowed::in_words).collect();
    kinds.dedup();
    everyday::together(&kinds)
}

/// Whether they said this name the way it is on the disk, with its ending or
/// without.
fn is_named_in(path: &Path, said: &str) -> bool {
    let said = said.to_lowercase();
    let parts = [path.file_name(), path.file_stem()].into_iter().flatten();
    let mut names = parts.map(|name| name.to_string_lossy().to_lowercase());
    names.any(|name| said.contains(&name))
}

/// The same request for each of the files on offer, by their whole names.
fn for_each(mut reply: Reply, whole: impl Fn(&str) -> String) -> Reply {
    for choice in &mut reply.choices {
        if choice.label == choice.say {
            choice.say = whole(&choice.label);
        }
    }
    reply
}

/// "2" or "the second one", when there is a list to pick from.
/// "2", with that many buttons in sight.
fn numbered(text: &str, choices: &[Choice]) -> Option<String> {
    let number: usize = text.trim().trim_end_matches('.').parse().ok()?;
    let choice = choices.get(number.checked_sub(1)?)?;
    Some(choice.say.clone())
}

/// The button that these words are for: pressed, or its label, its number or
/// what it says typed by hand.
fn which_button<'a>(text: &str, choices: &'a [Choice]) -> Option<&'a Choice> {
    let says = pick(text, choices).unwrap_or_else(|| text.trim().to_string());
    choices
        .iter()
        .find(|one| one.say.eq_ignore_ascii_case(says.trim()))
}

pub(super) fn pick(text: &str, choices: &[Choice]) -> Option<String> {
    let lower = text.trim().trim_end_matches('.').to_lowercase();
    // What is written on a button can be typed as well, without an apostrophe
    // or a question mark too. "Yes?" is not the button that says "Yes".
    let plain = |text: &str| -> String {
        let letters = text.trim().trim_end_matches(['.', '!']).chars();
        let letters = letters.filter(|c| !['\'', '\u{2019}'].contains(c));
        letters.flat_map(char::to_lowercase).collect()
    };
    let typed = plain(text);
    let is_it = |c: &&Choice| {
        let label = plain(&c.label);
        label == typed || label.strip_suffix('?') == Some(&typed)
    };
    if let Some(choice) = choices.iter().find(is_it) {
        return Some(choice.say.clone());
    }
    let word = lower
        .trim_start_matches("the ")
        .trim_start_matches("number ")
        .trim_end_matches(" one");
    let index = match word {
        "first" => 0,
        "second" => 1,
        "third" => 2,
        "fourth" => 3,
        "fifth" => 4,
        "last" => choices.len().checked_sub(1)?,
        number => match number.parse::<usize>() {
            Ok(number) => number.checked_sub(1)?,
            Err(_) => return which_one::among(text, choices),
        },
    };
    choices.get(index).map(|c| c.say.clone())
}

/// A request with the missing part filled in: what a file is called, or where
/// folders go.
fn answered(pending: Pending, said: &str) -> Making {
    let mut words: Vec<&str> = said.split_whitespace().collect();
    match pending {
        Pending::Name(paper) => {
            let lower = said.to_lowercase();
            for start in ["call it ", "name it "] {
                if lower.starts_with(start) {
                    words.drain(..2);
                }
            }
            Making::Paper(NewPaper {
                name: Some(words.join(" ")),
                ..paper
            })
        }
        Pending::Tree(tree) => {
            let small = [
                "in", "on", "to", "my", "the", "put", "them", "folder", "please",
            ];
            words.retain(|w| !small.contains(&w.to_lowercase().as_str()));
            Making::Tree(Tree {
                place: Some(words.join(" ")),
                ..tree
            })
        }
        _ => unreachable!("only these two are asked this way"),
    }
}

/// "Moved a.txt" is "moved a.txt" after a colon. Names keep their capitals.
pub(super) fn mid_sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_lowercase().chain(letters).collect())
        .unwrap_or_default()
}

/// What can be changed by asking, and which pages there are for the rest.
fn which_settings() -> Reply {
    let mine: Vec<String> = preferences::all()
        .iter()
        .map(|(name, example)| format!("{name}: \"{example}\""))
        .collect();
    let pages: Vec<String> = panels::installed().into_iter().map(|p| p.name).collect();
    let mut details = mine.join("\n");
    if !pages.is_empty() {
        details += &format!("\n\nPages I can open for the rest:\n{}", pages.join(", "));
    }
    Reply::say(t!("engine.of_them_just_by_asking_for", mine = mine.len())).details(details)
}

/// Said instead of a name: something else to do.
fn is_another_request(text: &str) -> bool {
    const ORDERS: &[&str] = &[
        "open", "show", "make", "find", "delete", "move", "copy", "turn", "close", "what",
        "what's", "how", "why", "install",
    ];
    let mut words = text.split_whitespace();
    let first = words.next().unwrap_or_default().to_lowercase();
    ORDERS.contains(&first.as_str()) && words.next().is_some()
}

/// The look that goes along with a dark or a light computer: what is said about
/// it, and the way back.
fn goes_with(dark: bool) -> Option<(String, String)> {
    let before = crate::core::theme::Theme::load();
    let name = before.goes_with(dark)?;
    let mut look = before.clone();
    look.name = name.to_string();
    look.colors = crate::core::theme::ready(name)?;
    look.save().ok()?;
    let back = [crate::core::undo::LOOK, &before.way_back(&look)].concat();
    Some((t!("dress.goes_along", name = name), back))
}

/// Said instead of a name: never mind, or take something back.
fn is_a_way_out(text: &str) -> bool {
    let low = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    [
        "undo",
        "undo that",
        "never mind",
        "nevermind",
        "forget it",
        "nothing",
        "help",
    ]
    .contains(&low.as_str())
}

/// Said again and again, it goes back step by step.
pub(super) fn is_plain_undo(text: &str) -> bool {
    let low = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    ["undo", "undo that", "undo it"].contains(&low.as_str())
}

/// A button that only takes back what was just done.
fn takes_it_back(button: &Choice) -> bool {
    [
        t!("engine.undo"),
        t!("asking.not_what_i_meant"),
        t!("engine.take_that_back"),
        t!("leaving.undo"),
        t!("mic_button.show_it"),
        t!("clock.show_it"),
        t!("temper.be_yourself_again"),
        t!("dns.back_to_usual"),
        t!("engine.back_to_local"),
        t!("own_desktop.a_window_again"),
    ]
    .contains(&button.label.as_str())
}

/// Whether a change is about how the desktop writes the time.
fn is_the_clock(set: &Set) -> bool {
    matches!(&set.place, Place::Setting { key, .. } if key == "clock-format")
}

/// The model's way of saying that this has to be looked up.
pub(super) const LOOK: &str = "LOOK";

/// Whether an answer uses something from a passage that wasn't in the question.
pub(super) fn comes_from(answer: &str, passage: &str, question: &str) -> bool {
    let asked = telling_words(question);
    let new: Vec<String> = telling_words(passage)
        .into_iter()
        .filter(|w| !asked.contains(w))
        .collect();
    overlap(answer, &new) > 0
}

pub(super) fn telling_words(question: &str) -> Vec<String> {
    const SMALL: &[&str] = &[
        "what", "when", "where", "which", "whose", "does", "have", "were", "with", "that", "this",
        "they", "them", "then", "there", "about", "from", "your", "said", "tell", "told", "many",
        "much", "will", "would", "could", "should", "been", "ever", "again", "last", "time",
    ];
    question
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 3 && !SMALL.contains(w))
        .map(str::to_string)
        .collect()
}

/// How many of the words are in a line, also as "rented" for "rent".
fn overlap(line: &str, words: &[String]) -> usize {
    let line = line.to_lowercase();
    let there: Vec<&str> = line.split(|c: char| !c.is_alphanumeric()).collect();
    words
        .iter()
        .filter(|word| {
            let stem = word.trim_end_matches('s');
            there
                .iter()
                .any(|w| w.strip_prefix(stem).is_some_and(|rest| rest.len() <= 3))
        })
        .count()
}

pub(super) fn changes_something(command: &str) -> bool {
    crate::core::exec::safety::assess(command).risk > Risk::Build
}

/// An order that nothing came of: said as it is, with what comes closest.
pub(super) fn not_done(order: &str) -> Reply {
    let close = abilities::about(order);
    if !is_told_to(order) {
        let reply = Reply::sorry(t!("engine.im_not_sure_what_you_meant_2"));
        return close.into_iter().fold(reply, |reply, ability| {
            reply.choice(ability.say, ability.say)
        });
    }
    let reply = Reply::sorry(match close.is_empty() {
        true => t!("engine.i_didnt_do_that_i_dont"),
        false => {
            t!("engine.i_didnt_do_that_im_not")
        }
    });
    close
        .into_iter()
        .fold(reply, |reply, ability| {
            reply.choice(ability.say, ability.say)
        })
        .choice(
            t!("engine.show_me_how"),
            format!("how do I {}", mid_sentence(order.trim())),
        )
}

/// Whether anything of a text shows in the window.
pub(super) fn has_something_to_see(text: &str) -> bool {
    let mut code = false;
    let mut in_a_tag = false;
    text.lines().any(|line| {
        if line.trim_start().starts_with("```") {
            code = !code;
            return false;
        }
        line.chars().any(|c| {
            match c {
                '<' if !code => in_a_tag = true,
                '>' if in_a_tag => {
                    in_a_tag = false;
                    return false;
                }
                _ => {}
            }
            !in_a_tag && (c.is_alphanumeric() || !c.is_ascii() && !c.is_whitespace())
        })
    })
}

/// Only about the window or the list of chats, so it doesn't belong in a chat.
pub(super) fn is_housekeeping(text: &str) -> bool {
    let bare = unwrapped(text).map(|(bare, _)| bare);
    let text = bare.as_deref().unwrap_or(text);
    chats::understand(text).is_some()
        || place::understand(text).is_some()
        || copying::understand(text).is_some()
        || copying::newest_on_top(text).is_some()
        || super::players::on_the_line(text).is_some()
        || own_parts::put(text).is_some()
        || matches!(understand(text), Some(Intent::NewChat))
        || private_chat::understand(text).is_some_and(|wish| wish != private_chat::Wish::Explain)
}

/// Told never to, a small model still ends with "Got it, Paco." now and then.
pub(super) fn not_to_himself(text: &str) -> String {
    let mut text = text.to_string();
    for (said, meant) in [
        (", Paco.", "."),
        (", Paco!", "!"),
        (", Paco?", "?"),
        (", Paco,", ","),
    ] {
        // "I'm your friend, Paco." is his name, and stays.
        while let Some(at) = text.find(said) {
            let start = text[..at].rfind(['.', '!', '?', '\n']).map_or(0, |s| s + 1);
            let before = text[start..at].to_lowercase();
            let of_himself = ["name", "me", "friend"];
            // "I'm your guide, Paco", but not "I'm doing fine, Paco".
            let is_him = [
                "i'm your ",
                "i am your ",
                "i'm the ",
                "i am the ",
                "i'm a ",
                "i am a ",
            ];
            if before.split_whitespace().any(|w| of_himself.contains(&w))
                || is_him.iter().any(|start| before.contains(start))
            {
                break;
            }
            text.replace_range(at..at + said.len(), meant);
        }
    }
    text
}

/// "Add the bar", not "can you add a bar?"
pub(super) fn is_told_to(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    let asks = [
        "can ", "could ", "do ", "does ", "is ", "are ", "will ", "would ", "what", "how", "why",
        "when", "who", "which", "where",
    ];
    might_be_an_order(text) && !asks.iter().any(|a| low.starts_with(a))
}

/// Writing and ideas are the model's own work, not the computer's.
pub(super) fn is_writing(text: &str) -> bool {
    const WORDS: &[&str] = &[
        "poem",
        "story",
        "joke",
        "essay",
        "write",
        "idea",
        "ideas",
        "advice",
        "explain",
        "translate",
    ];
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| WORDS.contains(&w))
}

/// "vlc" from "sudo apt-get install -y vlc".
fn one_word_after<'c>(command: &'c str, start: &str) -> Option<&'c str> {
    let name = command.strip_prefix(start)?;
    (!name.is_empty() && !name.contains(char::is_whitespace)).then_some(name)
}

/// What a yes would let happen, for who doesn't see the command.
fn in_plain_words(rating: &safety::Assessment) -> String {
    let mut does: Vec<&str> = rating.reasons.iter().map(String::as_str).collect();
    if rating.sudo {
        does.push(t!("engine.it_uses_your_rights"));
    }
    if does.is_empty() {
        return String::new();
    }
    t!("engine.what_that_does", what = does.join(", "))
}

/// What a command printed, without the command.
fn without_commands(details: &str) -> Option<String> {
    let shown = details.split("All I ran:").next().unwrap_or_default();
    let kept: Vec<&str> = shown
        .lines()
        .filter(|l| {
            let about = [
                "$ ",
                "in /",
                "in ~",
                "exit code ",
                "--- output",
                "--- errors",
            ];
            !about.iter().any(|start| l.starts_with(start))
        })
        .collect();
    let kept = kept.join("\n").trim().to_string();
    (!kept.is_empty()).then_some(kept)
}

/// "How do I …?": a command to learn from, not only to run.
/// Whether TalkOS knows what this means without a model, also with slips of
/// the finger in it.
pub(crate) fn is_built_in(text: &str) -> bool {
    is_known_exactly(text) || slips::mended(text, is_known_exactly).is_some()
}

/// The same, for words that are spelled right.
pub(super) fn is_known_exactly(text: &str) -> bool {
    let reworded = everyday::reword(text);
    let text = reworded.as_deref().unwrap_or(text);
    let this_year = chrono::Datelike::year(&chrono::Local::now());
    exactly(text).is_some()
        || commands::understand(text).is_some()
        || get_picture::understand(text).is_some()
        || read_page::understand(text).is_some()
        || again::understand(text).is_some()
        || thinking::understand(text).is_some()
        || temper::understand(text).is_some()
        || speaks::understand(text).is_some()
        || meant::about_ways(text).is_some()
        || everyday::understand(text).is_some()
        || schedule::about_plans(text).is_some()
        || schedule::understand(text).is_some()
        || to_do::understand(text).is_some()
        || make::understand(text, this_year).is_some()
        || look::understand(text).is_some()
        || old_chats::understand(text).is_some()
        || chats::understand(text).is_some()
        || place::understand(text).is_some()
        || hot_keys::understand(text).is_some()
        || typed_in::understand(text).is_some()
        || open_key::understand(text).is_some()
        || pieces::understand(text).is_some()
        || set_now::understand(text).is_some()
        || private_chat::understand(text).is_some()
        || copying::understand(text).is_some()
        || copying::newest_on_top(text).is_some()
        || super::players::on_the_line(text).is_some()
        || speaking_up::how_much(text).is_some()
        || super::slow::understand(text).is_some()
        || super::one_color::understand(text).is_some()
        || dress::understand(text).is_some()
        || super::as_background::understand(text).is_some()
        || browser::understand(text).is_some()
        || suggest::any_of(text).is_some()
        || own_parts::put(text).is_some()
        || searching::asks_how_it_works(text)
        || places::understand(text).is_some()
        || bookmarks::understand(text).is_some()
        || layouts::understand(text).is_some()
        || workspaces::understand(text).is_some()
        || desktop_words::on_its_own(text).is_some()
        || reads_at_once::understand(text).is_some()
        || few_words::understand(text).is_some()
        || get_picture::open_or_only_show(text).is_some()
        || reads_at_once::may_offer_the_cloud(text).is_some()
        || reads_at_once::may_take_over(text).is_some()
        || goes_along::understand(text).is_some()
        || old_talk::may_it_go(text).is_some()
        || bookmarks::connects_the_share(text).is_some()
        || whereis::asked(text).is_some_and(|(_, certain)| certain)
        || about::asks_which_version(text)
        || icons::understand(text).is_some()
        || icon_sizes::understand(text).is_some()
        || dns::understand(text).is_some()
        || firewall::understand(text).is_some()
        || networks::understand(text).is_some()
        || power_mode::understand(text).is_some()
        || app_notices::understand(text).is_some()
        || sound_devices::understand(text).is_some()
        || computer_name::understand(text).is_some()
        || time_zone::understand(text).is_some()
        || night_light::understand(text).is_some()
        || was_busy::understand(text).is_some()
        || looked_up::understand(text).is_some()
        || shape::understand(text).is_some()
        || back_then::understand(text).is_some()
        || changed::understand(text).is_some()
        || backup::understand(text).is_some()
        || snapshots::understand(text).is_some()
        || installers::understand(text).is_some()
        || installers::finishes_later(text)
        || resolution::understand(text).is_some()
        || housekeeping::understand(text).is_some()
        || finish::understand(text).is_some()
        || firmware::understand(text)
        || setup_screen::understand(text)
        || menu::understand(text).is_some()
        || said_before::understand(text).is_some()
        || news::understand(text)
        || wifi_password::understand(text)
        || in_use::understand(text).is_some()
        || folder_levels::understand(text).is_some()
        || read_in::understand(text).is_some()
        || self_test::understand(text).is_some()
        || sends::understand(text).is_some()
        || stays::understand(text).is_some()
        || timer::understand(text, &[], false).is_some()
        || mic_button::understand(text).is_some()
        || close_button::understand(text, false).is_some()
        || after_drop::understand(text).is_some()
        || save_it::understand(text).is_some_and(|w| !matches!(w, save_it::Wish::Perhaps(_)))
        || own_desktop::understand(text).is_some()
        || clock::understand(text).is_some()
        || beside_time::understand(text).is_some()
        || going::understand(text).is_some()
        || asked_first::understand(text).is_some()
        || permissions::understand(text).is_some()
        || tools_tab::understand(text).is_some()
        || one_password::understand(text).is_some()
        || drawn_here::understand(text).is_some()
        || help_menu::understand(text).is_some()
        || runs_on::understand(text).is_some()
        || players::understand(text).is_some()
        || suggest::understand(text).is_some()
        || setups::understand(text).is_some()
}

/// "Update talkos again real quick" without the words at its end and its start
/// that say when, or how nicely. `None` when there are none.
pub(super) fn without_small_words(text: &str) -> Option<String> {
    const SMALL: &[&str] = &[
        "again", "please", "pls", "plz", "now", "quickly", "asap", "already", "then", "too",
        "also", "thanks", "ok", "okay", "hey", "paco", "so", "well", "just",
    ];
    // One of these alone may be the whole point.
    const PAIRS: &[[&str; 2]] = &[
        ["right", "now"],
        ["real", "quick"],
        ["really", "quick"],
        ["once", "more"],
        ["for", "me"],
        ["thank", "you"],
    ];
    let all: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = all
        .iter()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .map(str::to_lowercase)
        .collect();
    let small = |word: &String| SMALL.contains(&word.as_str());
    let from = low.iter().position(|word| !small(word))?;
    let mut to = low.len();
    while to > from + 1 {
        if to > from + 2 && PAIRS.contains(&[&low[to - 2], &low[to - 1]]) {
            to -= 2;
        } else if small(&low[to - 1]) {
            to -= 1;
        } else {
            break;
        }
    }
    (to - from < all.len()).then(|| all[from..to].join(" "))
}

/// What is asked for in "can I ask you to open Firefox", and whether it only
/// asks if that is possible.
pub(super) fn unwrapped(text: &str) -> Option<(String, bool)> {
    const ASKS_FOR_IT: &[&str] = &[
        // A dare is an order too.
        "i bet you can't ",
        "i bet you cant ",
        "i bet you couldn't ",
        "i bet you won't ",
        "bet you can't ",
        "bet you cant ",
        "bet you couldn't ",
        "bet you won't ",
        "i dare you to ",
        "dare you to ",
        "i double dare you to ",
        "i challenge you to ",
        "see if you can ",
        "let's see if you can ",
        "lets see if you can ",
        "can you even ",
        "could you even ",
        "can you actually ",
        "could you actually ",
        "try to ",
        "can i ask you to ",
        "could i ask you to ",
        "may i ask you to ",
        "can i get you to ",
        "can i have you ",
        "could i have you ",
        "i would like you to ",
        "i'd like you to ",
        "id like you to ",
        "i want you to ",
        "i need you to ",
        "i was hoping you could ",
        "i was wondering if you could ",
        "i wonder if you could ",
        "do you think you could ",
        "do you think you can ",
        "would you be able to ",
        "would you be so kind to ",
        "would you be so kind as to ",
        "would it be ok to ",
        "will you ",
        "would you ",
        "could you maybe ",
        "can you maybe ",
        "can you ",
        "could you ",
        "you can ",
        "let's ",
        "lets ",
        "go ahead and ",
        "please ",
        "can we ",
        "could we ",
        "help me ",
        "i want to ",
        "i'd like to ",
        "id like to ",
        "i would like to ",
        "i need to ",
    ];
    const ASKS_WHETHER: &[&str] = &[
        "are you able to ",
        "is it possible to ",
        "is it possible for you to ",
        "would it be possible to ",
        "is there a way to ",
        "is there any way to ",
        "do you know how to ",
        "are you capable of ",
        "can talkos ",
        "can paco ",
        "does talkos ",
        "am i able to ",
        "can i ",
    ];
    let mut rest = text.trim();
    let mut only_asks = false;
    let mut found = false;
    while let Some((start, whether)) = ASKS_FOR_IT
        .iter()
        .map(|start| (*start, false))
        .chain(ASKS_WHETHER.iter().map(|start| (*start, true)))
        .find(|(start, _)| {
            rest.get(..start.len())
                .is_some_and(|said| said.replace('\u{2019}', "'").eq_ignore_ascii_case(start))
        })
    {
        rest = rest[start.len()..].trim_start();
        only_asks |= whether;
        found = true;
    }
    let mut rest = rest.trim_end_matches(['?', '.', '!', ' ']);
    for end in [" for me", " please", " or not"] {
        rest = rest.strip_suffix(end).unwrap_or(rest);
    }
    (found && !rest.is_empty()).then(|| (rest.to_string(), only_asks))
}

pub(super) fn only_looks(command: &str) -> bool {
    let rating = Plan::new(String::new(), vec![command.to_string()]).assess();
    rating.risk == Risk::ReadOnly && !rating.unsure
}

/// Whether to spend a model call on finding an action, rather than an answer.
pub(super) fn might_be_an_order(text: &str) -> bool {
    const STARTS: &[&str] = &[
        "can you",
        "could you",
        "please",
        "i want",
        "i need",
        "i'd like",
        "id like",
        "make",
        "turn",
        "set",
        "add",
        "adjust",
        "increase",
        "decrease",
        "lower",
        "raise",
        "reset",
        "go to",
        "launch",
        "shut",
        "lock",
        "pin",
        "unpin",
        "sort",
        "print",
        "save",
        "swap",
        "use",
        "stay",
        "keep",
        "don't",
        "put",
        "get",
        "give",
        "open",
        "close",
        "start",
        "stop",
        "run",
        "find",
        "look",
        "check",
        "show",
        "change",
        "move",
        "copy",
        "delete",
        "remove",
        "install",
        "uninstall",
        "undo",
        "restore",
        "empty",
        "clean",
        "clear",
        "download",
        "update",
        "connect",
        "disconnect",
        "switch",
        "take",
        "let's",
        "lets",
        "bring",
        "hide",
        "play",
        "kill",
        "quit",
        "rename",
        "compress",
        "extract",
        "unzip",
        "zip",
        "create",
        "convert",
        "resize",
        "help me",
        "my computer",
        "my screen",
        "the screen",
        "it's too",
        "its too",
        "enable",
        "disable",
    ];
    let lower = text.trim().to_lowercase();
    let starts = STARTS.iter().any(|s| {
        lower
            .strip_prefix(s)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    });
    starts && !is_writing(&lower)
}

fn done(action: &SystemAction) -> String {
    let on_off =
        |name: &str, on: bool| t!("engine.is", name = name, on = if on { "on" } else { "off" });
    match action {
        SystemAction::Volume(Level::Up) => t!("engine.louder").into(),
        SystemAction::Volume(Level::Down) => t!("engine.quieter").into(),
        SystemAction::Volume(Level::Set(n)) => t!("engine.volume_is_at", percent = n),
        SystemAction::Mute(true) => t!("engine.muted").into(),
        SystemAction::Mute(false) => t!("engine.sound_is_back_on").into(),
        SystemAction::Brightness(Level::Up) => t!("engine.brighter").into(),
        SystemAction::Brightness(Level::Down) => t!("engine.dimmer").into(),
        SystemAction::Brightness(Level::Set(n)) => t!("engine.brightness_is_at", percent = n),
        SystemAction::Wifi(on) => on_off("Wi-Fi", *on),
        SystemAction::Bluetooth(on) => on_off("Bluetooth", *on),
        SystemAction::DarkMode(true) => t!("engine.dark_mode_it_is").into(),
        SystemAction::DarkMode(false) => t!("engine.light_mode_it_is").into(),
        SystemAction::NightLight(on) => on_off(t!("engine.night_light"), *on),
        SystemAction::DoNotDisturb(true) => t!("engine.ill_keep_notifications_quiet").into(),
        SystemAction::DoNotDisturb(false) => t!("engine.notifications_are_back").into(),
        SystemAction::Screenshot => t!("engine.pick_what_to_capture").into(),
        SystemAction::Playing(true) => t!("engine.playing").into(),
        SystemAction::Playing(false) => t!("engine.paused").into(),
        SystemAction::PlayPause => t!("engine.okay").into(),
        SystemAction::NextTrack => t!("engine.next_one").into(),
        SystemAction::PreviousTrack => t!("engine.going_back_one").into(),
    }
}

/// Whether a command means something else in another folder: it names something
/// that is in there, or looks at the folder it is in.
fn needs_its_folder(command: &str, there: &Path) -> bool {
    const LOOKS_AROUND: &[&str] = &[
        "ls", "pwd", "tree", "du", "find", "git", "make", "cargo", "npm", "grep", "rg", "wc",
    ];
    let words: Vec<&str> = command.split_whitespace().collect();
    words
        .first()
        .is_some_and(|w| LOOKS_AROUND.contains(w) || w.starts_with("./"))
        || words[1.min(words.len())..].iter().any(|word| {
            let word = word.trim_matches(['"', '\'']);
            !word.starts_with(['/', '~', '-', '$'])
                && (word.contains('*') || there.join(word).exists())
        })
}

/// Bring one file back from the trash to where it was.
pub(super) fn out_of_the_trash(path: &Path) -> String {
    // The desktop's own way first. Without a desktop it can't see the trash,
    // so then the file goes back by the note the trash keeps beside it.
    format!(
        "at={0}; [ -e \"$at\" ] || gio trash --list 2>/dev/null \
         | from=\"$at\" awk -F '\\t' '$2 == ENVIRON[\"from\"] {{ print $1 }}' \
         | tail -n 1 | xargs -r -d '\\n' gio trash --restore; \
         [ -e \"$at\" ] || {{ \
             can=${{XDG_DATA_HOME:-$HOME/.local/share}}/Trash; note=; \
             while IFS= read -r one; do \
                 was=$(sed -n 's/^Path=//p' \"$can/info/$one\" | head -n 1); \
                 [ \"$(printf %b \"${{was//%/\\\\x}}\")\" = \"$at\" ] && note=$one; \
             done < <(ls -tr \"$can/info\" 2>/dev/null); \
             [ -n \"$note\" ] && mv -n -- \"$can/files/${{note%.trashinfo}}\" \"$at\" \
                 && rm -- \"$can/info/$note\"; \
         }}; \
         [ -e \"$at\" ] || {{ echo \"It isn't in the trash any more.\" >&2; exit 1; }}",
        quote(&path.to_string_lossy())
    )
}

/// Move something back, unless something else has taken its old place.
pub(super) fn back_again(from: &Path, to: &Path) -> String {
    format!(
        "[ -e {0} ] || {{ [ -e {1} ] && exit 0; echo \"It isn't there any more.\" >&2; exit 1; }}; \
         [ ! -e {1} ] || {{ echo \"Something else has its old place now.\" >&2; exit 1; }}; \
         mv -n -- {0} {1}",
        quote(&from.to_string_lossy()),
        quote(&to.to_string_lossy())
    )
}

/// "Firefox, Files and Terminal"
fn names(items: &[Item]) -> String {
    let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
    match names.as_slice() {
        [rest @ .., last] if !rest.is_empty() => {
            t!("engine.and", rest = rest.join(", "), last = last)
        }
        _ => names.join(""),
    }
}

pub(super) fn without_a_copy(why: &Without) -> Reply {
    let why = match why {
        Without::TooBig => t!("safe.its_too_much_to_keep_a").trim().to_string(),
        Without::Failed(what) => t!("safe.no_copy_of", what = what),
        _ => t!("safe.i_cant_undo_this_one").trim().to_string(),
    };
    let mut reply = Reply::ask(t!("safe.stopped_without_a_copy", why = why), "yes");
    reply.careful = true;
    reply
}

/// `cd box`, `x=1`, `ls`: nothing is changed by it, and it only counts for what
/// comes after.
fn only_moves_around(line: &str) -> bool {
    let around = |one: &lexer::Command| {
        matches!(
            one.name(),
            None | Some("cd" | "pushd" | "popd" | "export" | "set")
        ) && one.redirects.is_empty()
    };
    lexer::parse(line).is_ok_and(|script| {
        let fine = script.substitutions.is_empty() && script.commands.iter().all(around);
        fine || safety::assess(line).risk == Risk::ReadOnly
    })
}

/// A command has an option, a path or a file in it. A sentence hasn't.
fn looks_typed(said: &str) -> bool {
    said.split_whitespace()
        .skip(1)
        .any(|w| w.starts_with('-') || w.contains(['/', '.', '=', '$', '~']))
}

/// Places on the web that people ask for by name.
/// The number, and the day it was put on this computer.
/// When this Ubuntu was put on this computer. Its main folder was made then.
fn when_installed() -> Reply {
    let long_ago = std::time::UNIX_EPOCH + Duration::from_secs(20 * 365 * 24 * 3600);
    let made = std::fs::metadata("/")
        .and_then(|root| root.created())
        .ok()
        .filter(|made| *made > long_ago)
        // Not every disk keeps that. These are written once, at the start.
        .or_else(|| {
            ["/var/log/installer", "/etc/machine-id", "/etc/hostname"]
                .iter()
                .find_map(|file| std::fs::metadata(file).and_then(|f| f.modified()).ok())
        });
    match made {
        Some(made) => {
            let made = chrono::DateTime::<chrono::Local>::from(made);
            let when = chats::on_day_and_time(made);
            Reply::say(t!("engine.i_was_set_up_on_this", when = when))
        }
        None => Reply::sorry(t!("engine.this_disk_doesnt_keep_when_it")),
    }
}

fn which_version() -> String {
    let number = crate::core::this_version();
    let installed = std::fs::metadata("/var/lib/dpkg/info/talkos.list")
        .and_then(|list| list.modified())
        .map(|time| chrono::DateTime::<chrono::Local>::from(time).format("%B %-d"));
    let says = match installed {
        Ok(day) => t!("engine.talkos_installed_on", number = number, day = day),
        Err(_) => t!("engine.talkos", number = number),
    };
    match number.contains('~') {
        true => says + t!("engine.a_test_version"),
        false => says,
    }
}

/// Where a copy with this name goes, next to the first one. It keeps the
/// ending, and never the name of something that is there.
fn beside(source: &Path, name: Option<&str>) -> PathBuf {
    let own = |part: Option<&std::ffi::OsStr>| {
        part.map_or(String::new(), |part| part.to_string_lossy().into_owned())
    };
    let ending = match source.is_dir() {
        true => String::new(),
        false => own(source.extension()),
    };
    let stem = match source.is_dir() {
        true => own(source.file_name()),
        false => own(source.file_stem()),
    };
    let name = name.map_or(t!("engine.a_copy_of", name = stem), str::to_string);
    let called = |count: usize| {
        let has_one = Path::new(&name).extension().is_some_and(|e| *e == *ending);
        let number = match count {
            1 => String::new(),
            n => format!(" {n}"),
        };
        match ending.is_empty() || has_one && count == 1 {
            true => format!("{name}{number}"),
            false => format!("{name}{number}.{ending}"),
        }
    };
    (1..100)
        .map(|count| source.with_file_name(called(count)))
        .find(|path| !path.exists())
        .unwrap_or_else(|| source.with_file_name(called(100)))
}

pub(super) fn looks_secret(path: &Path) -> bool {
    const SECRET: &[&str] = &[
        "password",
        "secret",
        "credential",
        "id_rsa",
        "id_dsa",
        "id_ecdsa",
        "id_ed25519",
        ".p12",
        ".pfx",
        ".kdbx",
        "keyrings",
        // What browsers keep: who is signed in where.
        "cookies.sqlite",
        "login data",
        "logins.json",
        "logins-backup.json",
        "key4.db",
        ".key",
        ".pem",
        ".env",
        "token",
        ".gnupg",
        ".ssh",
        "wallet",
    ];
    let lower = path.to_string_lossy().to_lowercase();
    SECRET.iter().any(|s| lower.contains(s)) || path.file_name().is_some_and(|n| n == "Cookies")
}

/// A file's text, unless it is too big, not text, or looks like a secret.
pub(super) fn readable(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if looks_secret(path) || !meta.is_file() || meta.len() > 1_000_000 {
        return None;
    }
    String::from_utf8(std::fs::read(path).ok()?)
        .ok()
        .filter(|text| !text.contains('\0'))
}

/// About four letters to a token, which is close enough to plan with.
pub(super) fn tokens(text: &str) -> usize {
    text.len().div_ceil(4)
}

pub(super) fn last_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    match lines.len().checked_sub(count) {
        Some(skipped) if skipped > 0 => {
            format!("[{skipped} lines above]\n{}", lines[skipped..].join("\n"))
        }
        _ => lines.join("\n"),
    }
}

pub(super) fn last_or_first(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= count {
        return lines.join("\n");
    }
    t!(
        "engine.more_lines",
        lines = lines[..count].join("\n"),
        count = lines.len() - count
    )
}

pub(super) fn indent(text: &str) -> String {
    text.lines()
        .map(|l| format!("   {l}\n"))
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// The beginning of a command, for the one line that says it runs. Three dots
/// come after it there anyway.
pub(super) fn its_beginning(command: &str) -> String {
    let first = command.lines().find(|line| !line.trim().is_empty());
    let first: String = first.unwrap_or_default().trim().chars().take(60).collect();
    first.trim_end().to_string()
}

#[cfg(test)]
mod reads {
    use super::*;

    /// What a password opened is only for these.
    #[test]
    fn only_what_they_wrote_or_saw_is_by_their_own_hand() {
        let line = "sudo systemctl restart cups";
        let plan = |lines: &[&str]| {
            let lines = lines.iter().map(|line| (*line).to_string()).collect();
            Plan::new("Do it", lines)
        };
        let mut session = Session::default();
        for (heard, by_hand) in [
            (line, true),
            ("$ sudo systemctl restart cups", true),
            // A phrase that means it, or a part of a longer line.
            ("the usual", false),
            ("echo hi; sudo systemctl restart cups", false),
            ("", false),
        ] {
            session.heard = heard.into();
            assert_eq!(session.came_by_hand(&plan(&[line])), by_hand, "{heard}");
        }
        session.heard = "yes".into();
        session.said_yes_to = Pending::Plan(plan(&[line])).lines();
        assert!(session.came_by_hand(&plan(&[line])));
        assert!(!session.came_by_hand(&plan(&[line, "sudo true"])));
        // An update is the same whoever starts it, and not one that a model
        // wrote.
        let mut update = plan(&["sudo apt-get update && sudo apt-get upgrade -y"]);
        session = Session::default();
        assert!(session.came_by_hand(&update));
        update.own_idea = true;
        assert!(!session.came_by_hand(&update));
    }
}
