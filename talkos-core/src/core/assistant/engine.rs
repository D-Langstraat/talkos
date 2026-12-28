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
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;

use super::abilities;
use super::about::{self, About};
use super::again::{self, Acted};
use super::ambiguity::Reason;
use super::app_notices;
use super::around;
use super::asking;
use super::asks;
use super::back_then;
use super::backup;
use super::bash_or_talk::{self, Read};
use super::bookmarks;
use super::brain::{Brain, Carries, NoAnswer, Question, Source, StillDown, Task, Trouble};
use super::browser;
use super::changed;
use super::chats;
use super::claims;
use super::clock;
use super::cloud_voice::{self, KeyFor, VoiceWish};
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
use super::in_manuals;
use super::in_use;
use super::installers;
use super::intent::Approval;
use super::intent::{Fact, FileChange, FileRequest, Intent, What, MODEL_ACTIONS};
use super::just_happened;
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
use super::nearest::Near;
use super::networks;
use super::news;
use super::night_light;
use super::old_chats;
use super::open_key;
use super::open_parts;
use super::opposite;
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
use super::reading;
use super::reads_at_once;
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
use super::sends;
use super::sense;
use super::set_now;
use super::settings;
use super::setup_screen;
use super::setups::{self, Item, Setups, Thing, Wish};
use super::shape;
use super::slips;
use super::snapshots;
use super::sound_devices;
use super::speaking_up::{self, Topic};
use super::speaks;
use super::speech::{self, Speaker};
use super::stays;
use super::subject::Subject;
use super::suggest;
use super::sure;
use super::teach;
use super::temper;
use super::the_file::Found as FoundFiles;
use super::time_zone;
use super::timer;
use super::to_do;
use super::told;
use super::typed_in;
use super::understand::{
    all_of_a_kind, exactly, is_a_line_of_bash, kind_of, sum_goes_on, understand,
};
use super::update_rows::{self, Which};
use super::voice;
use super::was_busy;
use super::whereis;
use super::which_one;
use super::why;
use super::wifi_password;
use super::windows::{self, Move};
use super::work::{looks_up_a_word, Job};
use super::workspaces;
use super::yes_or_no::{self, Answer};
pub(super) use super::yes_or_no::{confirmation, Confirmation};
use super::{after_drop, close_button, save_it};
use super::{
    asked_first, beside_time, drawn_here, go_ahead, going, help_menu, one_password, permissions,
};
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
use crate::core::exec::journal::{self, Journal, Record};
use crate::core::exec::lexer;
use crate::core::exec::lock;
use crate::core::exec::mistakes::{better_form, known_mistake};
use crate::core::frustrations::Frustrations;
use crate::core::hands_off;
use crate::core::numbers::Marks;
use crate::core::ways::How;

use crate::core::exec::floor::{Fallen, Floor};
use crate::core::exec::how_far::how_far;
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
use crate::core::keep;
use crate::core::keys::{self, Secret};
use crate::core::memory::MemoryCache;
use crate::core::paths;
use crate::core::prompt_builder::PromptBuilder;
use crate::core::semantic_search::meaning::Embedder;
use crate::core::semantic_search::{chat_indexer, SemanticSearchService};
use crate::core::settings::{
    AiMode, CloudSettings, Housekeeping, Keep, Settings, Showing, Typos, VoiceSettings,
};
use crate::core::stores;
use crate::core::system_record::SystemRecord;
use crate::core::text::shorten;
use crate::core::theme::Theme;
use crate::core::timers::{Timer, Timers};
use crate::core::todos::{Todo, Todos};
use crate::core::undo::{Change, Done, Hand, Place, PutBack, Set, UndoLog, NEWEST};
use crate::interprocess_communication::messages::{SearchOptions, SearchScope, SearchSource};

/// A fact should be quick to read; a stuck probe must not hold up the answer.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest output shown in a reply.
const SHOWN_LINES: usize = 40;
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
    /// Where free pictures come from.
    pub pictures_from: String,
    pub pictures_second: String,
    /// What was found there.
    pub looked_up: super::looked_up::LookedUp,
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
            let said = match only_asks(&command) {
                true => not_run(),
                false => lock::as_one_of(whose_look(&command), || {
                    self.runner.run(&command, &self.home, PROBE_TIMEOUT)
                }),
            };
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
    match OPENS.iter().any(|one| command.contains(one)) {
        true => lock::For::Them,
        false => lock::For::ALook,
    }
}

/// While hands are off, what isn't sure to only read is not run either.
fn only_asks(command: &str) -> bool {
    hands_off::are_off() && !only_reads(command) && hands_off::stay_off()
}

fn not_run() -> Outcome {
    Outcome {
        exit_code: Some(1),
        ..Default::default()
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
    /// Keep this many commands, or none of those there are.
    Commands(Option<Keep>),
    /// The hidden box is open, for a key.
    Key(KeyFor),
    /// A question that would take the user's own material to the cloud.
    Send {
        question: Question,
        private: bool,
    },
    SelfChange(super::self_repair::Proposal),
    UndoSelfChange,
    PutBack,
    /// What belongs to this setup?
    Setup(String),
    /// What these words should do.
    Shortcut(String),
    /// What this desktop should be called.
    DesktopName(u32),
    ForgetEverything,
    DeleteChats(super::chats::Doomed),
    Learn(Lesson),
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
    /// What did you mean by this?
    Meant(String),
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
    /// This request is part of the chat, and not only about the window.
    pub(super) kept_request: bool,
    /// It was picked in the menu.
    /// The to-do that the hello asked about.
    pub(super) asked_about: std::cell::Cell<Option<i64>>,
    /// " in a private Firefox window": where the next thing opens.
    pub(super) opens_in: String,
    /// What was asked, in full also when it was only a button or a number.
    pub(super) asked_for: String,
    /// The sentence that this is about, when it is one that they made up
    /// themselves and that isn't Bash.
    pub(super) whole: Option<String>,
    /// What didn't open, because the sentence wants something else with it.
    pub(super) stays_closed: Option<String>,
    /// What opens goes to another desktop, and they stay on this one.
    pub(super) opens_elsewhere: bool,
    /// Something was started, and its window isn't there yet.
    pub(super) on_its_way: bool,
    /// Only a part of something was read for this answer.
    pub(super) read_in_part: bool,
    /// Something was read for this answer, a document or a page.
    pub(super) has_read: bool,
    /// The question that something was read for.
    pub(super) reads_for: Option<String>,
    /// A question that no manual answered.
    pub(super) not_in_manuals: Option<String>,
    /// This sign-in was looked at.
    pub(super) signed_in: bool,
    /// Started at the sign-in, and no window was there yet: what, why and
    /// since when.
    pub(super) late: Vec<(Todo, String, Instant)>,
    /// Planned for this sign-in and not open yet.
    pub(super) opens_next: VecDeque<Todo>,
    /// When someone said something last, and since when they were away before.
    pub(super) last_here: Option<chrono::DateTime<chrono::Local>>,
    pub(super) way: super::front::Way,
    /// The model read it already, and this is what it made of it.
    pub(super) settled: bool,
    /// Whether an answer in words gets a few words up front instead of the whole
    /// list.
    pub(super) lean: bool,
    /// What came out of the sum that was just asked.
    /// And how many lines ago that was.
    last_sum: Option<(f64, u8)>,
    /// What the line before was read as.
    pub(super) did_before: Option<String>,
    /// They asked for help with something bigger, and this answer talks it
    /// through.
    pub(super) helping: bool,
    /// And that is one job on this computer, which he can do for them.
    pub(super) about_a_job: bool,
    /// What they said was read as talk, so no rule turns the answer around.
    pub(super) is_talk: bool,
    /// What the model read last, so that nobody asks it twice.
    pub(super) was_read: Option<String>,
    /// What was taken for something was read together with what came before it.
    pub(super) came_after: bool,
    /// It was read by itself since, and means something else then.
    pub(super) only_there: bool,
    /// Wordings to read once more by themselves, when nobody waits. Those that
    /// mean the same then are kept.
    pub(super) to_read_alone: Vec<(String, String)>,
    /// Since when no model was there to read what they say.
    pub(super) unread: Option<std::time::Instant>,
    /// Words in the window that got others, and at which question that was.
    pub(super) relabelled: Option<(&'static crate::core::theme::Shown, usize)>,
    pub(super) asked_so_far: usize,
    pub(super) in_a_shortcut: bool,
    /// Why nothing could be read for its meaning, and when that was tried.
    pub(super) no_meaning: Option<(Instant, String)>,
    pub(super) away_since: Option<chrono::DateTime<chrono::Local>>,
    pub(super) by_menu: bool,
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
    /// What "it" stood for in the request that is being answered.
    pub(super) stood_for: Option<String>,
    /// What we are talking about, and what we were before that.
    pub(super) subject: Option<Subject>,
    /// The answer that is being given is about one of the backups.
    pub(super) kept_now: std::cell::Cell<Option<super::kept::Kept>>,
    pub(super) subject_before: Option<Subject>,
    /// A request is being tried by what its words stand for.
    pub(super) sensing: bool,
    /// What came second when a guess was made, for who says no to the first.
    pub(super) next_best: Option<String>,
    /// What it may have meant, not sure enough to do it.
    pub(super) hunch: Option<String>,
    /// Files and folders they have in front of them.
    pub(super) at_hand: super::at_hand::AtHand,
    /// What was let go over the window or the taco.
    pub(super) dropped: Option<super::dropped::Dropped>,
    /// How requests were read for their meaning.
    pub(super) meanings: super::nearest::Meanings,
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
    /// The kind of guess that the last answer went by, or asked about.
    pub(super) guess_of: Option<String>,
    /// Why he asked, or didn't, for the answer that is on its way.
    pub(super) decided: Option<Reason>,
    /// He asked what to do for words that he doesn't know, and said that he
    /// will remember it.
    pub(super) will_remember: bool,
    /// What he just did, until the next line shows whether it was wanted.
    pub(super) shaky: Option<super::frustrated::Shaky>,
    /// The row about it, while it can still be put right.
    pub(super) went_wrong: Option<i64>,
    pub(super) frustrations: Frustrations,
    /// A look at the whole sentence said that it wants an answer, and nothing
    /// done.
    pub(super) only_asks: bool,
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
    /// The player that was heard last, by its name on the bus.
    pub(super) last_player: RefCell<Option<String>>,
    /// Chats for which the model here had no name.
    pub(super) no_name_for: std::collections::HashSet<i64>,
    /// What was made of their numbers last, for "show me how".
    pub(super) last_worked: Option<super::lookups::LastWorked>,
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
    /// Someone's own words for a request are being followed.
    pub(super) following: bool,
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
            last_taught: None,
            on_the_output: None,
            brought_up: RefCell::default(),
            verdict: None,
            counts_to_24: false,
            kept_request: true,
            by_menu: false,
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
            stood_for: None,
            subject: None,
            kept_now: std::cell::Cell::new(None),
            subject_before: None,
            sensing: false,
            hunch: None,
            next_best: None,
            at_hand: super::at_hand::AtHand::default(),
            dropped: None,
            asked_about: std::cell::Cell::new(None),
            opens_in: String::new(),
            asked_for: String::new(),
            whole: None,
            stays_closed: None,
            opens_elsewhere: false,
            on_its_way: false,
            read_in_part: false,
            has_read: false,
            reads_for: None,
            not_in_manuals: None,
            signed_in: false,
            late: Vec::new(),
            opens_next: VecDeque::new(),
            last_here: None,
            relabelled: None,
            way: Default::default(),
            settled: false,
            lean: false,
            last_sum: None,
            did_before: None,
            helping: false,
            about_a_job: false,
            is_talk: false,
            was_read: None,
            came_after: false,
            only_there: false,
            to_read_alone: Vec::new(),
            unread: None,
            asked_so_far: 0,
            in_a_shortcut: false,
            no_meaning: None,
            away_since: None,
            meanings: super::nearest::Meanings::default(),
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
            guess_of: None,
            decided: None,
            will_remember: false,
            shaky: None,
            went_wrong: None,
            frustrations,
            only_asks: false,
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
            last_player: RefCell::default(),
            no_name_for: Default::default(),
            last_worked: None,
            looked_for_buttons: false,
            why_about: None,
            data_subject: None,
            data_before: None,
            noted: settings.clone(),
            following: false,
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

    /// The last things said, oldest first: what the person said, and what Paco
    /// answered.
    pub fn so_far(&self, most: usize) -> Vec<Said> {
        let mut all: Vec<Said> = Vec::new();
        for turn in &self.turns {
            let at = Some(turn.at);
            match turn.role {
                "user" => all.push(Said {
                    asked: turn.text.clone(),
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
        // Stopped before it had an answer.
        all.retain(|said| !said.answer.is_empty());
        let mut last = all.split_off(all.len().saturating_sub(most));
        bash_or_talk::mark(&mut last, &(self.parts.apps)());
        last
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
            // "End day" is an order, and "Mary Jane" isn't one.
            // "It's too dark" is no name either.
            || ((start == 0 || name == name.to_lowercase())
                && (slips::any_everyday_word(name) || name.split(' ').any(sense::is_known)))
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
        let (mut reply, opened) = open.through(seconds, || self.handle_it(session, text, progress));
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
        let text = without_a_slip(text);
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
        self.note_own_changes();
        if self.has_to_read && !self.by_menu {
            if let Err(e) = self.update_files() {
                self.log("WARN", &format!("file index update failed: {e}"));
            }
        }
        self.someone_is_here();
        self.asked_so_far += 1;
        self.was_read = None;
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
        if self.kept_request {
            self.remember("user", text, false);
        }
        runner::begin();

        if !matches!(understand(text), Some(Intent::WhatYouRan)) {
            self.ran.borrow_mut().clear();
        }
        // A yes, a number or a correction is about what was asked before it.
        let corrects = self.corrects(text) || matches!(session.pending, Some(Pending::Meant(_)));
        let of_its_own = self.kept_request
            && confirmation(text).is_none()
            && pick(text, &session.choices).is_none()
            && !corrects;
        let was_asked = session.pending.is_some() || session.asked_to_pick;
        let theirs = match pick(text, &session.choices).filter(|_| !was_asked) {
            Some(offer) => offer,
            None => text.to_string(),
        };
        self.asked_for.clone_from(&theirs);
        let a_button = self.by_menu || session.choices.iter().any(|c| c.say == text);
        self.pressed = a_button && session.pending.is_none() && is_known_exactly(text);
        // What is written on a button of mine needs no reading, and neither
        // does what they just said yes to.
        self.settled = accepted.is_some() || a_button && session.pending.is_none();
        let changes = self.open_changes();
        self.made = None;
        self.may_look_up = self.to_look_up.take();
        if self.may_look_up.is_some() {
            self.offered_to_look_up.clone_from(&self.may_look_up);
        }
        let came_up = self.at_hand.came_up;
        self.stood_for = None;
        self.hunch = None;
        self.next_best = None;
        self.only_asks = false;
        self.cut_off = None;
        self.brain.answered = None;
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
        let only_asks = !is_bash && of_its_own && !was_asked && self.only_wants_to_know(text);
        let made_up = !is_bash && of_its_own && !was_asked && !a_button && !only_asks;
        self.whole = made_up.then(|| text.to_string());
        self.stays_closed = None;
        let (reply, reached) = hands_off::while_asked(only_asks, || {
            let so = only_asks && !self.needs_reading(session, text);
            let so = so.then(|| self.what_is_so(text)).flatten();
            so.unwrap_or_else(|| self.answer(session, text, progress))
        });
        let reply = match (reached, self.stays_closed.take()) {
            (true, _) => self.by_what_is_so(session, text, progress),
            (false, Some(name)) => self.wants_something_with_it(session, text, &name, progress),
            (false, None) => reply,
        };
        self.whole = None;
        let reply = match self.to_install.take() {
            Some(path) => self.install_this(session, &path, progress),
            None => reply,
        };
        if self.conversation != chat {
            session.cwd = session.start.clone();
        }
        let reply = self.go_by_the_hunch(session, text, reply, progress);
        let reply = self.offer_the_model(session, text, reply);
        let reply = self.with_a_way_out(reply);
        let reply = match self.by_menu {
            true => reply,
            false => self.with_ways_to_save(reply),
        };
        if self.has_read {
            self.reads_for = Some(text.to_string());
        }
        let mut reply = self.with_something_to_see(session, text, reply, progress);
        if let Some((said, meant)) = accepted.filter(|_| reply.ok && !reply.missed) {
            // "The other one" stands for something else each time, unless it
            // means the same by itself.
            match asking::leans_on_the_last(&said) {
                true => self.to_read_alone.push((said, meant)),
                false => self.pick_up(&said, &meant, How::Yes),
            }
        }
        // Also where a model only worked out what was meant: that is what the
        // time went to.
        if reply.source == Source::BuiltIn {
            reply.source = self.brain.answered.take().unwrap_or_default();
        }
        let whole = self.stood_for.take().unwrap_or_else(|| text.to_string());
        let about = whole.clone();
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
                said: (whole != text).then(|| text.to_string()),
                missed: reply.missed,
                changed: now > changes,
                made: None,
                nothing: reply.missed
                    || self.acted.as_ref().is_none_or(|acted| acted.text != whole),
                nth: self.asked_so_far,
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
        let shown = (self.at_hand.came_up > came_up).then(|| self.at_hand.name());
        self.now_about(&about, &reply, shown.flatten());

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
        if let Some(talk) = &mut reply.talk {
            bash_or_talk::mark(talk, &(self.parts.apps)());
        }
        self.in_few_words(&mut reply);
        self.speak(&mut reply);
        let another_chat = std::mem::take(&mut self.from_another_chat);
        let private = match self.this_chat_goes_along() {
            // What he knows about them isn't part of that, nor an older chat.
            true => another_chat || self.learned.is_said_in(&reply.text),
            false => reply.details.is_some() || !reply.evidence.is_empty(),
        };
        if self.kept_request {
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
                shorten(&reply.text.replace(['"', '\n'], " "), 160)
            ),
        );
        reply
    }

    /// The one last place before an answer is shown. Marks, an empty box of
    /// code or nothing at all is no answer, wherever it came from.
    fn with_something_to_see(
        &mut self,
        session: &mut Session,
        text: &str,
        reply: Reply,
        progress: OnProgress,
    ) -> Reply {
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
        // Once more, by looking or doing.
        let job = match might_be_an_order(text) {
            true => Job::new(text),
            false => Job::question(text),
        };
        let again = self.work_on(session, job, progress);
        match has_something_to_see(&again.text) && (again.ok || again.asks) {
            true => again,
            false => self.not_done(text),
        }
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
        let version = concat!("version ", env!("CARGO_PKG_VERSION"));
        let before = self.parts.journal.last_note("version ");
        if before.as_deref() != Some(version) {
            self.parts.journal.note(version);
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
                Reply::say(Marks::here().write(value))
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

    /// "Talk os" is me, however it is written, where that makes it something I
    /// can do. A file may be called that as well.
    pub(super) fn with_my_name_in_one_word(&self, text: &str) -> Option<String> {
        let at = text.to_ascii_lowercase().find("talk os")?;
        let end = at + "talk os".len();
        let whole = !text[end..].starts_with(char::is_alphanumeric)
            && !text[..at].ends_with(char::is_alphanumeric);
        let joined = [&text[..at], "talkos", &text[end..]].concat();
        let helps = !self.does_that_in_so_many_words(text) && self.knows(&joined);
        (whole && helps).then_some(joined)
    }

    pub(super) fn answer(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        let in_one_word = self.with_my_name_in_one_word(text);
        let text = in_one_word.as_deref().unwrap_or(text);
        // Only right after it. Later the model sees what was said.
        let last = self.last_sum.take().filter(|_| session.pending.is_none());
        if let Some((last, ago)) = last {
            if let Some(sum) = sum_goes_on(text, last) {
                return self.calculate(&sum);
            }
            // One other thing in between, and it still goes on from there.
            self.last_sum = (ago < 1).then_some((last, ago + 1));
        }
        if let Some(reply) = self.by_shortcut(session, text, progress) {
            return reply;
        }
        if session.pending.is_none() {
            if let Some(ask) = preferences::word_for_word(text) {
                return self.change_setting(&ask);
            }
        }
        if let Some(reply) = self.how_it_was_worked_out(text) {
            return reply;
        }
        if let Some(reply) = self.teaches(session, text, progress) {
            return reply;
        }
        if let Some((_, ago)) = &mut self.last_taught {
            *ago += 1;
        }
        if session.pending.is_none() {
            if let Some(yes) = goes_along::understand(text) {
                return self.asks_before_the_cloud(yes);
            }
            if let Some(reply) = self.asks_into_a_closed_one(text) {
                return reply;
            }
        }
        // The buttons of the frustration log, in their own words.
        if let Some(reply) = self.about_frustrations(text) {
            return reply;
        }
        let needs_reading = self.needs_reading(session, text);
        if session.pending.is_none() && !self.in_a_shortcut && !needs_reading {
            // Keys that are pressed together come before words that are typed.
            let bare = unwrapped(text).map(|(bare, _)| bare);
            if let Some(wish) = hot_keys::understand(bare.as_deref().unwrap_or(text)) {
                return self.hot_keys(session, wish);
            }
            if let Some(wish) = self.wants_a_shortcut(text) {
                return self.do_with_shortcuts(session, wish);
            }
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
            Read::Without { script, program } if !answers_a_question => {
                return self.no_such_program(session, &script, &program);
            }
            Read::Talk
                if !answers_a_question
                    && confirmation(text).is_none()
                    && bash_or_talk::is_one_word(text) =>
            {
                // There is a program called `sam`, and people are called Sam.
                let is_me = self.first_words
                    && self.first_name(text).is_some()
                    && (!slips::has_their_words() || slips::is_a_name(text));
                let program = !is_me && bash_or_talk::runs_alone(text);
                if program && !self.knows(text) && !self.is_an_app(text) {
                    return self.bash(session, text, progress);
                }
            }
            Read::Talk if !answers_a_question && text.lines().count() > 1 => {
                if let Some(reply) = self.about_a_pasted_log(session, text) {
                    return reply;
                }
            }
            Read::Talk if !answers_a_question && what_follows(text).is_some() => {
                if let Some(reply) = self.about_what_follows(session, text, progress) {
                    return reply;
                }
            }
            Read::About { ask, script } => {
                session.pending = None;
                return self.about_a_script(session, &ask, &script, progress);
            }
            _ => {}
        }
        if !self.pressed && session.pending.is_none() {
            if let Some(reply) = self.at_first_sight(session, text, progress) {
                session.choices = reply.choices.clone();
                return reply;
            }
        }
        // No rule comes before this one, unless it takes in every word.
        if needs_reading {
            if let Some(reply) = self.read_whole(session, text, progress) {
                return reply;
            }
        }
        // Letter by letter as it was written, so before any slip is mended.
        if let Some(wish) = typed_in::understand(text) {
            return self.type_it_in(session, wish);
        }
        // About something he did, whatever it was about. Before any word in it
        // leads somewhere else, and with the slips taken out: it only looks.
        let as_meant = || slips::likeliest(text).and_then(|t| did_that::understand(&t));
        if let Some(asked) = did_that::understand(text).or_else(as_meant) {
            let reply = self.why_i_did_that(&asked);
            return self.still_asking(session, reply);
        }
        if let Some(asked) = did_that::asks_what_he_did(text) {
            let reply = self.what_i_just_did(&asked);
            return self.still_asking(session, reply);
        }
        if (answers_a_question || self.offered.is_some()) && did_that::asks_what_for(text) {
            if let Some(reply) = self.why_i_ask() {
                return self.still_asking(session, reply);
            }
        }
        if let Some(reply) = self.go_ahead(session, text, progress) {
            return reply;
        }
        // Every word of it is about their desktops, so nothing below takes it
        // apart or looks for a file in it.
        if !answers_a_question {
            if let Some(reply) = self.desktops(session, text, progress) {
                return reply;
            }
        }
        if !answers_a_question && !self.pressed && pick(text, &session.choices).is_none() {
            // Slips of the finger go first, so everything below reads what
            // was meant.
            if let Some(mended) = self.without_slips(text) {
                self.whole = self.whole.take().map(|_| mended.clone());
                return self.as_mended(session, &mended, progress);
            }
        }
        if !answers_a_question {
            if let Some(asks) = asks::split(text, &(self.parts.apps)()) {
                return self.one_by_one(session, asks, progress);
            }
        }
        // Before a plain "undo", which takes the last change whatever it was.
        // What names one thing and one place for it is no way back, whatever
        // was changed last: "put the network icon back in the menu".
        let plain_undo = match exactly(text) {
            Some(Intent::PutBack(PutBack::Last)) => true,
            Some(_) => false,
            None => !is_known_exactly(text) || again::understand(text).is_some(),
        };
        if !answers_a_question && !self.pressed && plain_undo {
            if let Some(reply) = self.back_to_before(session, text) {
                return reply;
            }
        }
        // A time in it makes it something for later. Whoever can only do it now
        // never gets it.
        if !answers_a_question && reading::of(text).is_none() {
            if let Some(reply) = self.for_a_time_i_didnt_get(text) {
                return reply;
            }
        }
        // Something else said instead of an answer drops the rest.
        let go_on = answers_a_question && !later.is_empty() && !is_built_in(text);
        let reply = self.first_answer(session, text, progress);
        if go_on {
            return self.the_rest(session, later, text, reply, progress);
        }
        if !reply.missed || answers_a_question || runner::stopping() {
            return reply;
        }
        // The name of a program that could be here, and no word at all.
        if bash_or_talk::is_one_word(text) && bash_or_talk::could_be_had(text) {
            return self.no_such_program(session, text, text);
        }
        if let Some(reply) = self.as_other_words(session, text, progress) {
            return reply;
        }
        // A model reads through a slip that the rules couldn't, and finds the
        // thing I can do behind words that I don't know.
        if !self.only_asks && (slips::likeliest(text).is_some() || might_be_an_order(text)) {
            if let Some(reply) = self.as_understood_by_model(session, text, progress) {
                return reply;
            }
        }
        if let Some(reply) = self.settings_page_for(text) {
            return reply;
        }
        if self.goes_on_talking(text) {
            let talk = self.chat(session, text, progress);
            if talk.ok {
                return talk;
            }
        }
        progress(Progress::Doing(t!("engine.looking_further").into()));
        let further = self.work_on(session, Job::after_a_miss(text, &reply.text), progress);
        // Its own miss says it better than a job that got nowhere.
        if further.ok || further.asks {
            further
        } else {
            reply
        }
    }

    fn is_an_app(&self, name: &str) -> bool {
        matches!(apps::find(&(self.parts.apps)(), name), Found::One(_))
    }

    /// "Where do I find the main valve?" in the middle of a talk about a tap is
    /// part of that talk, and not about a file. The model still says when it
    /// would have to look here.
    fn goes_on_talking(&self, text: &str) -> bool {
        let mut said = self.turns.iter().rev().filter(|t| t.role == "user");
        let was_talk = said.nth(1).is_some_and(|before| before.sent.is_some());
        let low = text.to_lowercase();
        let theirs = low.split_whitespace().any(|w| ["my", "our"].contains(&w));
        was_talk && ends_open(text) && !theirs && !is_about_the_computer(text)
    }

    /// What can only be read in the light of what was said or done before.
    fn after_what_was_before(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if let Some(any) = self.another_of_any(text) {
            if let Some(reply) = self.play_any(session, any, progress) {
                return Some(reply);
            }
        }
        if let Some(wish) = self.another_suggestion(text) {
            return Some(self.suggest(session, wish, progress));
        }
        if let Some(before) = self.the_desktop_before(text) {
            return Some(self.place(before));
        }
        if self.only_smaller_again(text) {
            return Some(self.place(place::Place::To("as-it-was")));
        }
        if let Some(reply) = self.move_what_is_there(session, text, progress) {
            return Some(reply);
        }
        // "I meant the folder" has a step of its own further down.
        if meant::correction(text).is_none() {
            if let Some(reply) = self.put_right_in_their_words(session, text, true, progress) {
                return Some(reply);
            }
        }
        self.roughly_meant(text)
            .or_else(|| self.half_understood(session, text, progress))
    }

    pub(super) fn first_answer(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        let before = self.data_before;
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
                return reply;
            }
        }
        self.has_seen_the_news();
        self.says_what_he_reads.set(false);
        self.says_its_back.set(false);
        if let Some(offer) = self.in_the_hello.take() {
            match offer.answered(text) {
                Some(whole) if offer.is_left_alone(whole) => {
                    return Reply::say(t!("engine.okay"));
                }
                Some(whole) if offer == super::untouched::Offer::Care => {
                    let every_day = whole == offer.answers()[0];
                    let how = match every_day {
                        true => Housekeeping::EveryDay,
                        false => Housekeeping::AskFirst,
                    };
                    let wish = housekeeping::Wish::Set(Which::All, how);
                    return self.housekeeping(session, wish, progress);
                }
                Some(whole)
                    if offer == super::untouched::Offer::LessMemory
                        && whole == offer.answers()[0] =>
                {
                    return self.keep_less_in_memory(session, progress);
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
                    return self.housekeeping(session, wish, progress);
                }
                Some(whole) => return self.answer(session, whole, progress),
                None => {}
            }
        }
        if let Some(reply) = self.about_my_list(session, text, progress) {
            return reply;
        }
        if session.pending.is_none() {
            if let Some(reply) = self.heard_about_a_to_do(session, text) {
                return reply;
            }
        }
        if session.pending.is_none() && just_happened::points_right_at_it(text) {
            if let Some(reply) = self.about_what_just_happened(session, text, progress) {
                return reply;
            }
        }
        if session.pending.is_some() {
            if let Some(reply) = self.answer_later(text) {
                session.pending = None;
                return reply;
            }
        }
        let will_remember = std::mem::take(&mut self.will_remember);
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
                Answer::AskAgain => return ask_again(session, pending),
                Answer::Off => return Reply::say(voice::left_alone()),
                Answer::Else => None,
            };
            match answer {
                None if matches!(pending, Pending::Setup(_)) => {
                    if let Pending::Setup(name) = pending {
                        return self.setup(session, &name, Wish::Is(setups::split_list(text)));
                    }
                }
                None if matches!(pending, Pending::DesktopName(_)) => {
                    if let Pending::DesktopName(number) = pending {
                        return self.name_desktop_as_said(number, text);
                    }
                }
                None if matches!(pending, Pending::Shortcut(_)) => {
                    if let Pending::Shortcut(words) = pending {
                        return self.make_a_shortcut(&words, text.trim());
                    }
                }
                None if matches!(pending, Pending::When(_)) => {
                    let said = pick(text, &session.choices).unwrap_or_else(|| text.to_string());
                    if let Pending::When(draft) = pending {
                        if let Some(reply) = self.answer_when(session, draft, &said) {
                            return reply;
                        }
                    }
                }
                None if matches!(pending, Pending::Look(_))
                    && pick(text, &session.choices).as_deref().unwrap_or(text)
                        == "just this once" =>
                {
                    if let Pending::Look(ask) = pending {
                        return self.look_once(session, &ask, progress);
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
                        return reply;
                    }
                }
                _ if matches!(pending, Pending::DeleteChats(_)) && text == "yes, everything" => {
                    if let Pending::DeleteChats(doomed) = pending {
                        return self.delete_chats(&doomed, true);
                    }
                }
                None if matches!(pending, Pending::Town(_))
                    && !is_a_way_out(text)
                    && !is_another_request(text)
                    && understand(text).is_none()
                    && text.split_whitespace().count() <= 5 =>
                {
                    if let Pending::Town(ask) = pending {
                        return self.town(session, text, ask);
                    }
                }
                None if matches!(pending, Pending::WhichNumber(..))
                    && episodes::number_in(text).is_some() =>
                {
                    let number = episodes::number_in(text);
                    if let (Pending::WhichNumber(group, play), Some(number)) = (pending, number) {
                        return self.it_is_number(session, &group, *play, number, progress);
                    }
                }
                None if matches!(pending, Pending::Meant(_)) && !is_a_way_out(text) => {
                    let picked = pick(text, &session.choices);
                    let explained = match meant::correction(text) {
                        Some(meant::Correction::Meant(whole)) => Some(whole),
                        _ => None,
                    };
                    // "Say it another way, and I'll remember it." With a
                    // question they went on to something else.
                    let promised = will_remember && !super::front::only_asks_all_along(text);
                    let surely = picked.is_some() || explained.is_some() || promised;
                    let whole = explained.or(picked).unwrap_or_else(|| text.to_string());
                    if let Pending::Meant(before) = pending {
                        let before = self.before.take().unwrap_or(Before {
                            text: before,
                            ..Before::default()
                        });
                        return self.do_what_was_meant(session, &before, &whole, surely, progress);
                    }
                }
                // "Make it 3 gigs": the same job, only not quite as it was
                // shown. No yes was given yet, so it is shown anew.
                None if matches!(pending, Pending::Job(_))
                    && says_how(text)
                    && !is_a_way_out(text)
                    && !self.knows(text) =>
                {
                    if let Pending::Job(job) = pending {
                        return self.work_on(session, job.but(text), progress);
                    }
                }
                // The next thing said is the name, or the place.
                None if matches!(pending, Pending::Name(_) | Pending::Tree(_))
                    && !is_a_way_out(text)
                    && !is_another_request(text)
                    && text.split_whitespace().count() <= 8 =>
                {
                    let said = pick(text, &session.choices).unwrap_or_else(|| text.to_string());
                    return self.make(session, answered(pending, &said));
                }
                None if matches!(pending, Pending::Blank(_))
                    && !is_a_way_out(text)
                    && text.split_whitespace().count() <= 8 =>
                {
                    let said = pick(text, &session.choices).unwrap_or_else(|| text.to_string());
                    if let Pending::Blank(start) = pending {
                        return self.answer(session, &format!("{start}{said}"), progress);
                    }
                }
                _ if matches!(pending, Pending::Size)
                    && resolution::keeps_the_size(text).is_some() =>
                {
                    let keep = resolution::keeps_the_size(text).unwrap_or_default();
                    return self.keep_the_size(keep);
                }
                _ if matches!(pending, Pending::SeeTerminal) => {
                    let picked = pick(text, &session.choices);
                    let text = picked.as_deref().unwrap_or(text);
                    if let Some(see) = commands::answer(text) {
                        return self.see_the_terminal(see);
                    }
                }
                // A bare yes to "the trash, or for good?" is the one that can
                // be taken back.
                _ if matches!(pending, Pending::Remove(..)) => {
                    let picked = pick(text, &session.choices);
                    let said = picked.as_deref().unwrap_or(text);
                    let which = yes_or_no::trash_or_gone(said, &session.question);
                    let Pending::Remove(removes, trashes) = pending else {
                        return Reply::say(voice::left_alone());
                    };
                    match which {
                        yes_or_no::Which::Gone => {
                            let mut removes = removes;
                            removes.for_good = true;
                            return self.run_plan(session, &removes, progress);
                        }
                        yes_or_no::Which::Trash => {
                            return self.run_plan(session, &trashes, progress)
                        }
                        yes_or_no::Which::Neither => {
                            return Reply::say(t!("engine.okay_nothing_is_deleted"))
                        }
                        yes_or_no::Which::Unclear => {
                            return ask_again(session, Pending::Remove(removes, trashes))
                        }
                        yes_or_no::Which::Other => {}
                    }
                }
                Some(answer) => return self.settle(session, pending, answer, progress),
                // "Back up before every update" is no other wish. It joins the
                // update that waits for a yes, and nothing is asked twice.
                None if matches!(&pending, Pending::Plan(plan) if snapshots::is_an_update(plan)) => {
                    let picked = pick(text, &session.choices);
                    let said = picked.as_deref().unwrap_or(text);
                    let Pending::Plan(plan) = pending else {
                        return Reply::say(voice::left_alone());
                    };
                    if snapshots::understand(said) == Some(snapshots::Wish::BeforeUpdates(true)) {
                        return self.on_and_then_update(session, plan, progress);
                    }
                }
                // While the box is open, someone may ask where keys come from.
                None if matches!(pending, Pending::Key(_)) => {
                    session.pending = Some(pending);
                    let picked = pick(text, &session.choices);
                    let text = picked.as_deref().unwrap_or(text);
                    match understand(text) {
                        Some(Intent::Key(wish)) => return self.about_key(session, wish),
                        _ => session.pending = None,
                    }
                }
                // "Delete it?" "Keep it."
                None if resolution::only_keep(text) => {
                    return self.settle(session, pending, Confirmation::No, progress);
                }
                // Anything else is a new request, and the old one is dropped.
                None => self.log("INFO", "pending request dropped"),
            }
        } else {
            match confirmation(text) {
                // Nothing was asked, so there is nothing to guess.
                None if resolution::only_keep(text) => return Reply::say(voice::yes_to_what()),
                Some(Confirmation::No) => {
                    let about = self.about_what_was_done(session, text, progress);
                    return about.unwrap_or_else(|| Reply::say(t!("engine.okay")));
                }
                Some(_) if self.may_look_up.is_some() => {
                    if let Some(reply) = self.about_looking_up(session, "look it up", progress) {
                        return reply;
                    }
                }
                // It is done, and they are glad: no reason to take it back.
                Some(_)
                    if !session.choices.is_empty() && session.choices.iter().all(takes_it_back) =>
                {
                    return Reply::say(t!("engine.okay"));
                }
                // One button is an offer, and this takes it.
                Some(_)
                    if session.choices.iter().filter(|c| !takes_it_back(c)).count() == 1
                        || session.choices.iter().any(|c| c.say == "no") =>
                {
                    let only = session.choices.remove(0).say;
                    return self.press(session, &only, progress);
                }
                // I did ask, in my own words, and a yes goes on from there.
                Some(_) if self.asked_in_talk == Some(self.asked_so_far - 1) => {
                    return self.chat(session, text, progress)
                }
                Some(_) if self.asked_last() => return Reply::say(t!("voice.what_will_it_be")),
                Some(_) => return Reply::say(voice::yes_to_what()),
                None => {}
            }
        }
        // What waited for an answer got something new instead. It is read as
        // anything else that they say.
        let unread = self.was_read.as_deref() != Some(text);
        if unread && self.needs_reading(session, text) {
            if let Some(reply) = self.read_whole(session, text, progress) {
                return reply;
            }
        }
        // The number on a button is that button, whatever was talked about
        // before it.
        if let Some(say) = numbered(text, &session.choices) {
            session.choices.clear();
            return self.press(session, &say, progress);
        }
        let slipped = text.trim().parse().is_ok_and(|n: usize| n > 0 && n < 30);
        let talking = self.asked_in_talk == Some(self.asked_so_far.saturating_sub(1));
        if slipped && session.pending.is_none() && session.choices.len() > 1 && !talking {
            let count = session.choices.len();
            return Reply {
                choices: std::mem::take(&mut session.choices),
                ..Reply::ask_back(t!("engine.only_so_many", count = count))
            };
        }
        if session.pending.is_none() && !is_known_exactly(text) {
            if let Some(say) = session.earlier_button(text) {
                return self.answer(session, &say, progress);
            }
        }
        if let Some(reply) = self.desktops(session, text, progress) {
            return reply;
        }
        if !self.pressed {
            if let Some(reply) = self.after_what_was_before(session, text, progress) {
                return reply;
            }
        }
        if is_a_hello(text) {
            let reply = Reply::say(self.greeting());
            return match self.asked_for_the_terminal.get() {
                Some(true) => self.ask_for_the_terminal(session, Reply::say(t!("engine.hey_2"))),
                _ => reply,
            };
        }
        if let Some(wish) = self.timer_wish(text) {
            return self.timers(session, wish);
        }
        // The greeting asked, and this is the first thing said after it.
        // A hello has no numbers beside what can be picked.
        if asked_in_the_greeting && text.trim().parse::<u32>().is_err() {
            if let Some(see) = commands::answer(text) {
                return self.see_the_terminal(see);
            }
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
        if !in_the_menu {
            if let Some(reply) = self.about_what_was_done(session, text, progress) {
                return reply;
            }
        }
        if self.settings.voice.speak && self.speaker.was_just_heard() {
            if let Some(to) = cloud_voice::only_louder(text) {
                return self.act(session, Intent::Voice(VoiceWish::Loud(to)), progress);
            }
        }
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
            if let Some(reply) = self.about_what_is_kept(session, text) {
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
            if let Some(reply) = self.about_the_subject(session, text, progress) {
                return reply;
            }
        }
        if let Some(reply) = self.about_their_ways(text) {
            return reply;
        }
        if let Some(reply) = self.about_looking_up(session, text, progress) {
            return reply;
        }
        if let Some(what) = meant::correction(text) {
            if let Some(reply) = self.put_it_right(session, what, progress) {
                return reply;
            }
        }
        if let Some(reply) = self.put_right_in_their_words(session, text, false, progress) {
            return reply;
        }
        // Words that were explained once, unless they lead to each other.
        if !self.following && !in_the_menu {
            let theirs = self.learned.wants(text);
            if let Some(whole) = theirs.filter(|whole| !whole.eq_ignore_ascii_case(text)) {
                self.whole = None;
                self.following = true;
                let reply = self.answer(session, &whole, progress);
                self.following = false;
                return reply;
            }
        }
        if let Some(yes) = goes_along::understand(text) {
            return self.asks_before_the_cloud(yes);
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
        if let Some(reply) = self.why_it_went_away(session) {
            return reply;
        }
        if understand(text).is_none() && self.asks_why_that_failed() {
            return self.explain_failure(session, false, progress);
        }
        if self.asks_about_what_is_shown(text) {
            return self.explain(session, What::Last, progress);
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
            return self.answer(session, &picked, progress);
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
        if let Some(wish) = suggest::understand(text) {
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
        if let Some(one) = self.a_paper_they_mean(text) {
            session.results = vec![one.clone()];
            return self.read_documents(session, text, vec![one], progress);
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
                return self.first_answer(session, EMPTY_THE_TRASH, progress);
            }
            _ => {}
        }
        if let Some(parts) = open_parts::read(text, &(self.parts.apps)()) {
            if let Some(reply) = self.open_in_parts(&parts) {
                return reply;
            }
        }
        // Words from another kind of computer, where they lead to something.
        if let Some(here) = super::elsewhere::certain(text).filter(|here| self.knows(here)) {
            return self.first_answer(session, &here, progress);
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
        if let Some(on_top) = copying::newest_on_top(bare.as_deref().unwrap_or(text)) {
            return self.put_newest(on_top);
        }
        if let Some(reply) = self.put_own_part(bare.as_deref().unwrap_or(text)) {
            return reply;
        }
        if let Some(wish) = pieces::understand(bare.as_deref().unwrap_or(text)) {
            return match wish {
                pieces::Wish::TimeOrClock if self.clock_is_there() => {
                    self.answer(session, "what time is it", progress)
                }
                wish => self.pieces(wish),
            };
        }
        if let Some(to) = browser::understand(text) {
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
            // A long request that names no real folder says more than I heard.
            let misheard = match &intent {
                Intent::FindFiles(FileRequest {
                    folder: Some(folder),
                    ..
                }) => text.split_whitespace().count() > 7 && self.folder(folder).is_none(),
                _ => false,
            };
            if let Some(better) = self.second_opinion(text, &intent) {
                return self.as_mended(session, &better, progress);
            }
            // One word of a long sentence isn't enough to switch something.
            if matches!(intent, Intent::System(_)) && !self.sensing && !self.agrees(text, &intent) {
                if let Some(reply) = self.as_understood_by_model(session, text, progress) {
                    return reply;
                }
                self.hunch = intent.in_words();
                let unsure = Reply::missed(t!("engine.im_not_sure_what_you_meant"));
                return self.go_by_the_hunch(session, text, unsure, progress);
            }
            if !misheard {
                return self.act(session, intent, progress);
            }
            return self.work_on(session, Job::new(text), progress);
        }
        if let Some(other) = opposite::turned_round(bare.as_deref().unwrap_or(text)) {
            self.stood_for = other.in_words();
            return self.act(session, other, progress);
        }
        // "Again" and "real quick" change nothing about what it is. Read with
        // them, only a guess would be left, and that could be another job.
        if let Some(plain) = without_small_words(text).filter(|plain| is_built_in(plain)) {
            return self.first_answer(session, &plain, progress);
        }
        // The same request in a politer or more careful wrapping.
        if let Some((bare, only_asks)) = unwrapped(text).filter(|(bare, _)| is_built_in(bare)) {
            if only_asks {
                return Reply::say(t!("engine.yes_i_can")).choice(t!("engine.do_it"), bare);
            }
            return self.first_answer(session, &bare, progress);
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
        if let Some(reply) = self.as_other_words(session, text, progress) {
            return reply;
        }
        self.no_known_request(session, text, progress)
    }

    /// None of the rules knows it. Then it is a question, a wish in other
    /// words, or talk.
    pub(super) fn no_known_request(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        if let Some(reply) = self.told_before(text) {
            return reply;
        }
        if let Some(reply) = self.about_what_just_happened(session, text, progress) {
            return reply;
        }
        if !is_about_the_computer(text) {
            if let Some(reply) = self.known_from_media(text) {
                return reply;
            }
            if let Some(reply) = self.read_before(text) {
                return reply;
            }
        }
        if let Some(answer) = self.canon_answer(text) {
            self.data_subject = my_data::is_about(text);
            return Reply::say(self.with_where_it_runs(answer)).for_anyone();
        }
        // How TalkOS works is known. A model would guess.
        match self.about(text) {
            Some(About::Known(answer)) => {
                self.data_subject = my_data::is_about(text);
                return Reply::say(self.with_where_it_runs(answer)).for_anyone();
            }
            // What it sees and keeps is no matter of taste: the model isn't
            // even asked.
            Some(About::WithCanon(_)) if my_data::asks_about_keeping(text) => {
                return self.what_i_do_know(text)
            }
            Some(About::WithCanon(_)) => {
                // "Can my boss read our chats" has an answer of its own.
                if let Some(Near::Data(what, wants)) = self.data_near(text) {
                    self.data_subject = Some(what);
                    return Reply::say(self.about_their_data((what, wants))).for_anyone();
                }
                return self.chat_about(session, text, progress);
            }
            None => {}
        }
        if let Some((name, _)) = whereis::asked(text) {
            if let Some(reply) = self.where_is(session, &name, false) {
                return reply;
            }
        }
        // A long wish means several things at once to a search by meaning:
        // "take the file called ... and let it go, it has been sent". Read
        // whole, a model says it in a few words that I know.
        if wishes_at_length(text) && !self.only_asks {
            if let Some(reply) = self.as_understood_by_model(session, text, progress) {
                return reply;
            }
        }
        if let Some(reply) = self.as_the_nearest(session, text, progress) {
            return reply;
        }
        if settings::asks_where(text) {
            if let Some(reply) = self.settings_page_for(text) {
                return reply;
            }
        }
        if in_manuals::may_be_in_them(text) {
            if let Some(reply) = self.ask_the_manuals(text, progress) {
                return reply;
            }
        }
        // A question about this computer is answered by looking.
        if asks_about_this_computer(text) {
            return self.work_on(session, Job::question(text), progress);
        }
        if asks_how(text) {
            progress(Progress::Doing(t!("engine.looking_up_how").into()));
            if let Some(reply) = self.show_how(session, text) {
                return reply;
            }
        }
        if let Some(reply) = self.settings_page_for(text) {
            return reply;
        }
        if let Some(wish) = pieces::thing_and_place(text) {
            return self.pieces(wish);
        }
        // These can only mean work on files, so there is nothing to ask first.
        if !self.only_asks && is_file_work(text) || is_an_investigation(text) {
            return self.work_on(session, Job::new(text), progress);
        }
        let likely = slips::likeliest(text);
        // A few words that ask and tell nothing are most likely an order. With
        // a model for meanings, that was looked at above.
        let short = self.parts.embedder.is_none()
            && self.hunch.is_none()
            && (2..=6).contains(&text.split_whitespace().count())
            && !text.contains('?')
            && !talks_or_asks(text)
            && !only_tells(text)
            && !is_writing(text);
        let may_do =
            short || might_be_an_order(text) || likely.as_deref().is_some_and(might_be_an_order);
        if may_do && !self.only_asks && !shape::is_only_words(text) {
            if let Some(reply) = self.as_understood_by_model(session, text, progress) {
                return reply;
            }
        }
        if let Some(reply) = self.page_instead(text).filter(|_| !self.only_asks) {
            return reply;
        }
        // For a few words, asking back is quicker than talking around it.
        if text.split_whitespace().count() <= 8 && !text.contains('?') {
            let nothing = Reply::sorry("");
            let reply = self.go_by_the_hunch(session, text, nothing, progress);
            if reply.ok {
                return reply;
            }
        }
        self.chat(session, text, progress)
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
            Intent::WorkOn(goal) => self.work_on(session, Job::new(&goal), progress),
            Intent::Recipe { summary, command } => {
                let command = self.where_it_is(command);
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
            Intent::Forget(words) => self.forget(session, &words),
            Intent::SetMode(mode) => self.set_mode(session, mode, progress),
            Intent::AskCloud(question) => self.ask_the_cloud(session, question, progress),
            Intent::Voice(wish) => self.change_voice(session, wish, progress),
            Intent::Key(wish) => self.about_key(session, wish),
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
            if let Pending::SelfChange(proposal) = &pending {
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
                match pending {
                    Pending::Job(job) => {
                        if let Some(job) = job.done_here() {
                            return self.work_on(session, job, progress);
                        }
                    }
                    Pending::Send { question, private } => {
                        self.brain.here_this_time = true;
                        let reply = self.finish_answer(session, question, false, private, progress);
                        self.brain.here_this_time = false;
                        return reply;
                    }
                    _ => {}
                }
            }
            return Reply::say(voice::left_alone());
        }
        session.said_yes_to = pending.lines();
        match pending {
            Pending::SeeTerminal => self.see_the_terminal(See::Always),
            Pending::Offered(request) => self.answer(session, &request, progress),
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
            Pending::SelfChange(proposal) => self.apply_self_change(proposal, progress),
            Pending::UndoSelfChange => self.do_undo_self_change(progress),
            Pending::PutBack => self.do_put_back(1, None),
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
            Pending::ForgetEverything => self.forget_matching(""),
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
            Pending::Meant(before) => {
                session.pending = Some(Pending::Meant(before));
                Reply::ask_back(t!("engine.which_one_say_it_in_other"))
            }
            Pending::Job(job) => {
                let here = self.here(session);
                let waiting = job.waiting().map(|plan| may_go_unasked(plan, &here));
                let mut reply = self.work_on(session, *job, progress);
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
        Some(reply)
    }

    /// "What does this do?" with a script under it. Only "run this" runs it.
    fn about_a_script(
        &mut self,
        session: &mut Session,
        ask: &str,
        script: &str,
        progress: OnProgress,
    ) -> Reply {
        let low = ask.to_lowercase();
        let has = |any: &[&str]| {
            low.split(|c: char| !c.is_alphanumeric())
                .any(|w| any.contains(&w))
        };
        let runs = has(&["run", "execute", "try", "do"]);
        let asks = ask.contains('?') || has(&["what", "why", "how", "explain", "does", "not"]);
        if runs && !asks {
            return self.bash(session, script, progress);
        }
        let evidence = vec![Evidence::new("the script that was pasted", script)];
        let question = t!("engine.this_is_about_the_script_dont", ask = ask);
        self.explain_evidence(session, &question, evidence, progress)
            .choice(t!("engine.run_it"), format!("$ {script}"))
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
        if plan.undo.is_none() {
            text.push_str(cover.in_words());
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
                command = shorten(&plan.commands.join("; "), 60)
            ),
            false => plan.summary.clone(),
        }));
        let mut cwd = self.cwd(session);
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
        session.cwd = Some(cwd);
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
            (true, _) => voice::done(),
            (false, true) if self.moved_to(session, plan) => {
                return Reply::say(t!(
                    "engine.youre_in_now",
                    session = paths::friendly(&self.cwd(session))
                ))
            }
            (false, true) => voice::nothing_to_say(),
            (false, false) => voice::here_it_is(),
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
    fn no_such_program(&mut self, session: &mut Session, line: &str, name: &str) -> Reply {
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

    /// A log with or without a question above or under it.
    fn about_a_pasted_log(&mut self, session: &mut Session, text: &str) -> Option<Reply> {
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let is_log = |line: &str| logs::read(line, said_at::now()).is_some();
        let from = lines.iter().position(|l| is_log(l)).filter(|at| *at < 3)?;
        let to = lines.iter().rposition(|l| is_log(l))?;
        self.about_a_log(session, &lines[from..=to].join("\n"))
    }

    /// "What does this mean: segfault at 0": it is about what follows, whatever
    /// happened here a moment ago.
    fn about_what_follows(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let (ask, what) = what_follows(text)?;
        if let Some(reply) = self.about_a_log(session, what) {
            return Some(reply);
        }
        let evidence = vec![Evidence::new(t!("engine.what_you_typed"), what)];
        session.results.clone_from(&evidence);
        Some(self.explain_evidence(session, ask, evidence, progress))
    }

    /// "What does that mean?", "is this bad?", right under what a command
    /// printed.
    fn asks_about_what_is_shown(&self, text: &str) -> bool {
        let low = text.to_lowercase();
        let words: Vec<&str> = low
            .split(|c: char| !(c.is_alphanumeric() || c == '\''))
            .filter(|w| !w.is_empty())
            .collect();
        let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
        let points = has(&["that", "this", "it", "these", "those", "all", "here", "any"]);
        let about = has(&[
            "mean",
            "means",
            "meaning",
            "bad",
            "serious",
            "normal",
            "worry",
            "worried",
            "wrong",
            "problem",
            "problems",
            "trouble",
            "okay",
            "ok",
            "fine",
            "understand",
            "english",
            "concern",
            "concerned",
            "dangerous",
            "matter",
            "matters",
            "important",
        ]);
        let asks = text.trim_end().ends_with('?')
            || has(&[
                "what", "what's", "whats", "is", "are", "should", "do", "does", "explain",
            ]);
        if !points || !about || !asks || words.len() > 12 {
            return false;
        }
        let Some((said, shown)) = &self.last_answer else {
            return false;
        };
        if self.verdict.as_ref() == Some(said) {
            return true;
        }
        let Some(shown) = shown else {
            return false;
        };
        let first = shown
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default();
        let printed = self.commands_that_ran().pop();
        !first.is_empty()
            && printed
                .is_some_and(|r| r.stdout_tail.contains(first) || r.stderr_tail.contains(first))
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
        find::search(&self.parts.home, &query, 5)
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
            let hit = find::search(&self.parts.home, &query, 5)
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
        if only_asks(command) {
            self.log("INFO", &format!("only asked, not run: {command}"));
            return not_run();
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
                let hits = find::search(&self.parts.home, &query, 5);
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
            [] => match (self.not_there(&wanted), apps::package_for(&lower)) {
                (Some(reply), _) => reply,
                (_, Some(package)) => Reply::sorry(t!("engine.theres_no_here_yet", said = said))
                    .choice(t!("engine.install_one"), format!("install {package}")),
                (_, None) => Reply::missed(t!("engine.i_cant_find_an_app_or", said = said)),
            },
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

    /// What TalkOS has no setting for still has a page in GNOME's Settings.
    /// This one is sure of itself, and comes before a model.
    fn settings_page_for(&mut self, text: &str) -> Option<Reply> {
        // There is a better idea already, and it waits to be asked.
        if self.hunch.is_some() && !settings::wants_the_page(text) {
            return None;
        }
        if !self.parts.desktop.has_preferences() || !settings::may_be_one(text) {
            return None;
        }
        let panels = (self.parts.panels)();
        let panel = match settings::asks_for_a_page(text) {
            true => panels::best(&panels, text),
            // What a model could still set for them goes to the model first.
            false if preferences::mentioned(text) => None,
            // One word of a long sentence is little to go by.
            false if text.split_whitespace().count() >= meant::LONG => None,
            // Only a page that has the switch comes before a model, which may
            // know something here that does it.
            false => panels::sure(&panels, text)
                .filter(|page| panels::fit(&panels, page, text) == panels::Fit::Holds)
                .filter(|page| !wants_more_than(page, text)),
        };
        match panel {
            Some(panel) if settings::wants_the_page(text) => Some(self.open_page(&panel, text)),
            Some(panel) => self.offer_the_page(&panel, text),
            None if settings::names_settings(text) => {
                let open = self.parts.desktop.settings_command(None)?;
                Some(self.launch("Settings", &open))
            }
            None => None,
        }
    }

    /// The page to end at when nothing else could do it.
    pub(super) fn page_instead(&mut self, text: &str) -> Option<Reply> {
        if self.hunch.is_some() && !settings::wants_the_page(text) {
            return None;
        }
        if !self.parts.desktop.has_preferences() || !settings::may_be_one(text) {
            return None;
        }
        let panel = panels::best(&(self.parts.panels)(), text)?;
        match settings::wants_the_page(text) {
            true => Some(self.open_page(&panel, text)),
            false => self.offer_the_page(&panel, text),
        }
    }

    /// They want something done, and one word of it led to a page. That is good
    /// for an offer, and opening it unasked would be something else.
    fn offer_the_page(&mut self, panel: &panels::Panel, text: &str) -> Option<Reply> {
        let name = &panel.name;
        match panels::fit(&(self.parts.panels)(), panel, text) {
            // A plain order for something on that page, and I can't do it.
            panels::Fit::Holds
                if might_be_an_order(text) && !self.only_asks && !wants_more_than(panel, text) =>
            {
                Some(self.open_page(panel, text))
            }
            panels::Fit::Not => Some(self.open_page(panel, text)),
            _ => Some({
                Reply::sorry(t!("engine.no_switch_for_that_yet", name = name)).choice(
                    t!("engine.open_that_page"),
                    t!("engine.open_the_settings_for", name = name),
                )
            }),
        }
    }

    /// Open the page that has what was asked for. Where no page has it, that is
    /// what I say, with what I can do about the same thing.
    pub(super) fn open_page(&mut self, panel: &panels::Panel, asked: &str) -> Reply {
        let name = &panel.name;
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
            return Reply::say(says);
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
            Err((why, change)) => {
                self.log("WARN", &format!("change not written down: {why}"));
                let hand = Hand {
                    runner: self.parts.runner.as_ref(),
                    home: &self.parts.home,
                    copies: &self.parts.copies,
                };
                match hand.put_back(&change) {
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
            own_code: false,
            undone: false,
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
                        Pending::PutBack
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
                    any_step |= !change.undo.is_empty();
                    if others.len() < change.set.len() || !change.undo.is_empty() {
                        asked.clone_from(&change.asked);
                        done.push(change.about.clone());
                    }
                    left.extend(others);
                }
                Err(why) => {
                    let why = why.trim_end_matches('.');
                    return Reply::sorry(if change.undo.is_empty() {
                        t!(
                            "engine.i_couldnt_put_the_back",
                            about = change.about,
                            why = why
                        )
                    } else {
                        t!("engine.i_couldnt_undo_that", why = why)
                    });
                }
            }
        }
        if done.is_empty() && left.is_empty() {
            return Reply::say(t!("engine.theres_nothing_like_that_for_me"));
        }
        if let Err(e) = self.parts.undo.save(all) {
            self.log("WARN", &format!("undo not written down: {e}"));
        }
        done.sort();
        done.dedup();
        let one_step = any_step && done.len() == 1;
        let mut says = match done.len() {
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
                            env = env!("CARGO_PKG_VERSION"),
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
        let disks =
            self.run_quietly("df -P -l -x tmpfs -x squashfs -x overlay -x devtmpfs -x efivarfs");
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
        let query = Query {
            words: said.split_whitespace().map(str::to_string).collect(),
            kind: Some(Kind::Folder),
            ..Query::default()
        };
        find::search(&self.parts.home, &query, 1)
            .pop()
            .map(|hit| hit.path)
    }

    fn find_files(&mut self, session: &mut Session, request: &FileRequest) -> Reply {
        let root = match &request.folder {
            Some(said) => match self.folder(said) {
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
        let mut hits = find::search(&root, &query, 9);
        if hits.is_empty() && query.kind.is_some() && !query.words.is_empty() {
            // People say file for a folder, and document for a sheet.
            query.kind = None;
            hits = find::search(&root, &query, 9);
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
                let Some(folder) = self.folder(&said) else {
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
            Some(said) => match self.folder(said) {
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
                find::search(&root, &query, usize::MAX)
                    .into_iter()
                    .map(|h| h.path)
                    .collect()
            }
            Some(ext) => {
                let everything = find::search(&root, &Query::default(), usize::MAX);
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
        if files.iter().any(|p| self.parts.home.starts_with(p)) {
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
        plan.show_first = files.len() > MANY_FILES;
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
        let mut hits = find::search(root.unwrap_or(&self.parts.home), &query, 4);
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
        let mut hits = find::search(root.unwrap_or(&self.parts.home), &query, 500);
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
        let mut hits = find::search(&self.parts.home, &query, 6)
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
        match self.parts.files.as_mut() {
            Some(index) => {
                index.update(&roots)?;
                Ok(index.len())
            }
            None => Err("the file index isn't available".to_string()),
        }
    }

    // -- memory -----------------------------------------------------------

    /// What was said before that has the words of this question in it.
    fn recall_talk(&mut self, question: &str) -> Vec<Evidence> {
        self.from_another_chat = true;
        let words = telling_words(question);
        if words.is_empty() {
            return Vec::new();
        }
        if let Err(e) = self.search.index_chats(&self.parts.memory) {
            self.log("WARN", &format!("chat index update failed: {e:?}"));
        }
        let scope = SearchScope {
            sources: Some(vec![SearchSource::Chat]),
            ..SearchScope::default()
        };
        let options = SearchOptions {
            top_k: 12,
            min_score: Some(0.12),
        };
        let embedder = self.parts.embedder.as_deref();
        let found = self
            .search
            .find(&words.join(" "), &scope, &options, embedder);
        let asked = question.trim();
        found
            .into_iter()
            .filter_map(|hit| {
                // Only what they said themselves counts, and the question is
                // in there by now too.
                let lines: Vec<&str> = hit
                    .text
                    .lines()
                    .filter(|l| l.starts_with("user: ") && !l.ends_with(asked))
                    .collect();
                let said = lines.iter().max_by_key(|line| overlap(line, &words))?;
                // One shared word is chance, unless there is only one.
                (overlap(said, &words) >= words.len().min(2)).then(|| {
                    let when = hit
                        .time_ms
                        .and_then(chrono::DateTime::from_timestamp_millis)
                        .map_or_else(
                            || "earlier".to_string(),
                            |t| {
                                t.with_timezone(&chrono::Local)
                                    .format("%B %-d, %Y")
                                    .to_string()
                            },
                        );
                    let said = said.trim_start_matches("user: ");
                    Evidence::new(format!("our chat on {when}"), shorten(said, 400))
                })
            })
            .take(3)
            .collect()
    }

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
                self.erase_from_chats(&lesson);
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
        let reply = Reply::say(t!("engine.this_is_what_i_know_about")).details(lines.join("\n"));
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
        self.forget_matching(words)
    }

    fn forget_matching(&mut self, words: &str) -> Reply {
        match self.learned.forget(words, &self.parts.memory) {
            Ok(gone) if gone.is_empty() => Reply::say(t!(
                "engine.you_havent_told_me_anything_about",
                words = words
            )),
            Ok(gone) => {
                for lesson in &gone {
                    self.erase_from_chats(lesson);
                }
                Reply::say(voice::forgotten())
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
            self.brain.mode = self.settings.ai.mode;
            self.brain.share_personal = self.settings.cloud.share_personal_context;
            self.brain.asks_first = self.settings.cloud.ask_first;
            self.parts.files = FileIndex::open_default().ok();
        }
        if has(Kind::Settings) || has(Kind::CloudKey) {
            self.brain.cloud = None;
        }
    }

    /// Forgetting a fact means the chats that mention it lose it too, or
    /// search would bring it straight back.
    fn erase_from_chats(&mut self, lesson: &Lesson) {
        let Lesson::Note(text) = lesson else {
            return;
        };
        for wording in [text.clone(), lesson.describe()] {
            let wording = wording.trim_end_matches('.');
            let erased = self
                .parts
                .memory
                .erase_text(wording)
                .map_err(|e| e.to_string())
                .and_then(|()| chat_indexer::erase_text(wording))
                .and_then(|()| stores::scrub_records(wording).map_err(|e| e.to_string()));
            if let Err(e) = erased {
                self.log("WARN", &format!("old chats not cleaned: {e}"));
            }
            let lower = wording.to_lowercase();
            self.turns
                .retain(|t| !t.text.to_lowercase().contains(&lower));
        }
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

    /// Think here or in the cloud from now on.
    pub(super) fn now_in(&mut self, mode: AiMode) -> Reply {
        self.settings.ai.mode = mode;
        self.brain.mode = mode;
        if mode == AiMode::Local {
            // Turning it on again is a new choice.
            self.settings.cloud.share_personal_context = false;
            self.brain.share_personal = false;
        }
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
    fn about(&self, text: &str) -> Option<About> {
        let settings = self.parts.memory.load_character_settings().ok()?;
        let character = self.characters.get(&settings.active_character)?;
        about::read(
            text,
            &self.canon,
            character.character_canon(),
            &self.settings,
        )
    }

    fn canon_answer(&self, text: &str) -> Option<String> {
        let settings = self.parts.memory.load_character_settings().ok()?;
        let character = self.characters.get(&settings.active_character)?;
        // To the project it asks about TalkOS. To someone talking to Paco it
        // asks about Paco.
        let asked = text.to_lowercase();
        let text = match asked.trim_end_matches(['?', '!', '.', ' ']) {
            "who are you" => "tell me who you are",
            _ if about::asks_who_made_it(text) => "who invented talkos",
            _ => text,
        };
        // "Paco, who are you?", "so you're Paco, right?"
        let name = character.name().to_lowercase();
        let bare = asked.replace(',', " ");
        let bare = bare.trim_end_matches(['?', '!', '.', ' ']);
        let called = bare
            .strip_prefix(&format!("{name} "))
            .or_else(|| bare.strip_suffix(&format!(" {name}")))
            .map(str::trim);
        if called == Some("who are you") {
            return self.canon_answer("who are you");
        }
        let canon = character.character_canon();
        self.canon
            .resolve(text, canon)
            .or_else(|| self.canon.resolve(called?, canon))
    }

    /// For a question about what TalkOS sees or keeps that has no answer of its
    /// own: what is certain, and that the rest isn't written down.
    fn what_i_do_know(&mut self, text: &str) -> Reply {
        let what = my_data::is_about(text).unwrap_or(my_data::What::All);
        self.data_subject = Some(what);
        let known = self.about_their_data((what, my_data::Wants::Sees));
        Reply::say(t!("engine.i_dont_have_exactly_that_written", known = known))
            .choice(t!("engine.what_do_you_store_2"), "what do you store?")
            .choice(t!("engine.how_private_are_you"), "how private are you?")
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

    /// The part of the talk with the model that stays the same.
    pub(super) fn how_to_talk(&self) -> String {
        let mut system = self.persona();
        system.push_str(&abilities::all_for_prompt());
        let temper = self.parts.memory.load_character_settings();
        system.push_str(&temper::for_the_model(&temper.unwrap_or_default()));
        system.push_str(match self.learned.brief() {
            Some(true) => "Answer in one or two sentences.\n",
            Some(false) => "Answer in full, with the detail that helps.\n",
            None => "",
        });
        system.push_str(&format!(
            "When a question has two or three likely meanings, answer each in a few words: \
             \"Mercury? The planet is ..., the metal is ...\".\n\
             If the answer depends on this very computer, such as its date of installation, \
             what is on it, how it is set up, how it is doing or what happened on it, then \
             don't answer: write only the word {LOOK}, and it will be looked up.\n"
        ));
        system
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
        let Some(local) = self.brain.local.clone() else {
            return;
        };
        if self.brain.mode == AiMode::Cloud {
            return;
        }
        let requests: Vec<_> = [
            (Task::Understand, super::front::how_to_read()),
            (Task::Chat, self.how_to_talk()),
        ]
        .into_iter()
        .map(|(task, system)| self.brain.opening(task, system))
        .collect();
        std::thread::spawn(move || {
            for request in requests {
                local.prepare(request);
            }
        });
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
                    build = PromptBuilder::new(character.as_ref(), &settings).build(),
                    name = name,
                    user = user
                )
            }
            None => String::new(),
        }
    }

    /// Let a model name one of the known actions. It never acts by itself.
    /// The sentence without its slips of the finger, when that makes it one
    /// that I know and it isn't one yet.
    fn without_slips(&self, text: &str) -> Option<String> {
        let likeliest = slips::likeliest(text)?;
        if self.knows(text) {
            return None;
        }
        let mended = slips::mended(text, |text| self.knows(text));
        if let Some(mended) = &mended {
            if !self.is_private() {
                self.log("INFO", &format!("read as \"{mended}\""));
            }
        }
        // Two requests in one: each of them has to be known.
        mended.or_else(|| {
            asks::split(&likeliest, &(self.parts.apps)())
                .filter(|asks| asks.iter().all(|ask| self.knows(ask)))
                .map(|_| likeliest)
        })
    }

    /// The gist is clear and some of the words aren't: asked back, in words of
    /// mine that do it.
    fn roughly_meant(&mut self, text: &str) -> Option<Reply> {
        if self.sensing || self.by_menu || self.following || self.stood_for.is_some() {
            return None;
        }
        let request = place::roughly(text).or_else(|| suggest::roughly(text))?;
        let settled = self.learned.wants(text).is_some()
            || self.learned.is_known_wrong(text, request)
            || self.corrects(text)
            || self.knows(text)
            || told::read(text, None).is_some();
        if settled {
            return None;
        }
        self.offered = Some((text.to_string(), request.to_string()));
        Some(
            Reply::did_you_mean(t!("engine.did_you_mean_2", request = request))
                .choice(t!("engine.yes_do_that"), request),
        )
    }

    /// What was typed with slips in it is done as it was meant. Where a wrong
    /// guess would hurt, I say what I understood first.
    pub(super) fn as_mended(
        &mut self,
        session: &mut Session,
        mended: &str,
        progress: OnProgress,
    ) -> Reply {
        if self.would_hurt(mended) {
            return Reply::did_you_mean(t!("engine.did_you_mean", mended = mended))
                .choice(t!("engine.yes_do_that"), mended);
        }
        self.stood_for = Some(mended.to_string());
        self.answer(session, mended, progress)
    }

    /// Whether this takes something away without asking first by itself.
    pub(super) fn would_hurt(&self, text: &str) -> bool {
        // What "it" stands for was asked for before.
        if pieces::understand(text).is_some() || again::understand(text).is_some() {
            return false;
        }
        if chats::understand(text).is_some() {
            return self.settings.chats.delete_without_asking && takes_away(text);
        }
        match exactly(text) {
            Some(Intent::Files(FileChange::Trash { .. } | FileChange::Move { .. })) => {
                icons::understand(text).is_none()
            }
            Some(
                Intent::Forget(_)
                | Intent::ForgetFolder(_)
                | Intent::Command(_)
                | Intent::Several(_)
                | Intent::UndoSelfChange
                | Intent::Recipe { .. },
            ) => true,
            // These say what they are about to do, and wait for a yes.
            Some(Intent::Power(_) | Intent::System(_) | Intent::Change(_)) => false,
            _ => takes_away(text) && icons::understand(text).is_none(),
        }
    }

    /// Let a model work out what was asked. It gets what I can do, and what it
    /// picks goes the same way as if it had been typed.
    pub(super) fn as_understood_by_model(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if asks_what_was(text) {
            return None;
        }
        // Read once is enough, and an order of his own needs no reading.
        let was_read = self.was_read.as_deref() == Some(text);
        if self.way != super::front::Way::Rules
            && !was_read
            && !self.settled
            && !self.sensing
            && !self.nobody_reads()
        {
            return self.by_the_model(session, text, progress);
        }
        progress(Progress::Doing(
            t!("engine.working_out_what_you_mean").into(),
        ));
        let (intent, clean) = self.ask_for_an_action(text)?;
        let clean = clean.filter(|clean| {
            !clean.eq_ignore_ascii_case(text)
                && self.knows(clean)
                && !forgets_the_name(text, clean)
                && !(sense::wants_to_be_told(text) && sense::writes(clean))
        });
        // The words say the same to a rule: two who agree are no guess.
        let agreed = self.sense_of(text).map(|sense| sense.request);
        let clean = clean.filter(|clean| !self.learned.is_known_wrong(text, clean));
        // Two or three words out of a whole sentence are no reading of it. An
        // order that nothing of mine is for gets worked out step by step.
        let says_little = |clean: &String| super::fits::leaves_most(text, clean);
        let guess = clean
            .clone()
            .or_else(|| intent.as_ref().and_then(Intent::in_words));
        if guess.as_ref().is_some_and(says_little) && might_be_an_order(text) && !self.only_asks {
            return Some(self.work_on(session, Job::new(text), progress));
        }
        let clean = clean.filter(|clean| !says_little(clean));
        let writes = |request: &str| {
            (sense::writes(request) || pieces::changes_it_all(request))
                && !agreed
                    .as_ref()
                    .is_some_and(|a| a.eq_ignore_ascii_case(request))
        };
        let changes = |request: &str| {
            writes(request)
                || matches!(
                    exactly(request),
                    Some(Intent::System(_) | Intent::Change(_) | Intent::Power(_))
                )
        };
        let request = clean
            .clone()
            .or_else(|| intent.as_ref().and_then(Intent::in_words))
            .filter(|request| changes(request));
        let wonders = |request: &String| super::fits::only_wonders(text, request);
        if request.as_ref().is_some_and(wonders) {
            return None;
        }
        // What was named is left out, so it isn't that.
        let request = request.filter(|request| !self.leaves_out_a_name(text, request));
        let clean = clean.filter(|clean| !self.leaves_out_a_name(text, clean));
        if let Some(request) = request.filter(|r| writes(r) || !self.lies_near(text, r)) {
            self.offered = Some((text.to_string(), request.clone()));
            return Some(
                Reply::did_you_mean(t!("engine.did_you_mean_2", request = request))
                    .choice(t!("engine.yes_do_that"), request)
                    .choice(t!("reply.no"), "no"),
            );
        }
        // The pick has to say what the sentence says.
        let guess = clean.clone().or_else(|| intent.as_ref()?.in_words());
        if let Some(guess) = guess {
            if let Some(reply) = self.better_than(session, text, &guess, progress) {
                return Some(reply);
            }
        }
        if let Some(clean) = clean {
            let reply = self.as_mended(session, &clean, progress);
            self.note_what_it_meant(text, &clean, &reply);
            return Some(reply);
        }
        // "which time" is no answer to "move the time to the right".
        if matches!(&intent, Some(Intent::Command(c)) if looks_up_a_word(c, text)) {
            return None;
        }
        Some(match intent? {
            // The user's own words are a better goal than a retelling.
            Intent::WorkOn(_) => self.work_on(session, Job::new(text), progress),
            // Told to change something, a look is the first step and never the
            // answer.
            Intent::Command(c) if claims::wants_a_change(text) && only_looks(&c) => {
                self.work_on(session, Job::new(text), progress)
            }
            intent => {
                let known = intent.in_words();
                self.a_model_said_it.set(true);
                let reply = self.act(session, intent, progress);
                self.a_model_said_it.set(false);
                if let Some(known) = known {
                    self.note_what_it_meant(text, &known, &reply);
                }
                reply
            }
        })
    }

    /// The action that a model picks, and the request as it understood it.
    fn ask_for_an_action(&mut self, text: &str) -> Option<(Option<Intent>, Option<String>)> {
        let names: Vec<&str> = MODEL_ACTIONS.iter().map(|a| a.name).collect();
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new("system", how_to_understand()),
                LlmChatMessage::new("user", text),
            ],
            schema: Some(json!({
                "type": "object",
                "properties": {
                    "request": { "type": "string" },
                    "action": { "type": "string", "enum": names },
                    "target": { "type": "string" }
                },
                "required": ["request", "action", "target"]
            })),
            max_tokens: Some(160),
            ..Question::with(Carries::OnlyTheirWords)
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
        let choice: serde_json::Value = super::brain::json_in(&answer.text);
        let intent = Intent::from_model(choice["action"].as_str()?, choice["target"].as_str()?);
        let clean = choice["request"].as_str().map(|r| r.trim().to_string());
        Some((intent, clean.filter(|c| !c.is_empty())))
    }

    /// Talk changes nothing. When it says that something was done, or is
    /// about to be, the real thing is done instead, if there is one.
    fn only_what_is_so(
        &mut self,
        session: &mut Session,
        text: &str,
        mut reply: Reply,
        progress: OnProgress,
    ) -> Reply {
        if is_writing(text) {
            return reply;
        }
        let all = claims::sentences(&reply.text);
        // An order that is answered with "I can do that" wasn't done.
        let acted = all.iter().any(|s| {
            claims::reports_an_act(s) || (might_be_an_order(text) && claims::only_offers(s))
        });
        // "I don't know how" is no place to stop.
        if !acted && is_told_to(text) && all.iter().any(|s| claims::gives_up(s)) {
            self.log(
                "INFO",
                &format!("gave up, not said: {}", shorten(&reply.text, 200)),
            );
            return self.page_instead(text).unwrap_or_else(|| Reply {
                source: reply.source,
                took_ms: reply.took_ms,
                ..self.not_done(text)
            });
        }
        // A command that they would have to type, though I can run it.
        let mine = match acted || wants_to_type(text) {
            true => None,
            false => all.iter().find_map(|s| self.could_run(s)),
        };
        // In a talk about Firefox "go to its settings" is what they asked for.
        let away = |s: &str| !self.is_talk && claims::sends_away(s, text);
        let wrong = |s: &str| away(s) || self.names_what_i_cant_find(s, text);
        if !acted && mine.is_none() && !all.iter().any(|s| wrong(s)) {
            return reply;
        }
        self.log(
            "WARN",
            &format!("not true, not said: {}", shorten(&reply.text, 200)),
        );
        if acted {
            progress(Progress::Doing(
                t!("engine.working_out_what_you_mean").into(),
            ));
            // Asked before for what looks like an order.
            let order = might_be_an_order(text);
            if order {
                return self.work_on(session, Job::new(text), progress);
            }
            if let Some(reply) = self.as_understood_by_model(session, text, progress) {
                return reply;
            }
        }
        let left = claims::without(&reply.text, |s| {
            unfounded(s, text)
                || self.names_what_i_cant_find(s, text)
                || mine.is_some() && self.could_run(s).is_some()
        });
        let offer = mine.and_then(|command| self.offer_to_run(session, &command, &left));
        if let Some(offer) = offer {
            return Reply {
                source: reply.source,
                took_ms: reply.took_ms,
                ..offer
            };
        }
        if left.is_empty() {
            return Reply {
                source: reply.source,
                took_ms: reply.took_ms,
                ..match only_tells(text) {
                    true => Reply::say(t!("engine.good_to_know")),
                    false => self.not_done(text),
                }
            };
        }
        reply.text = left;
        reply
    }

    /// The command that a sentence tells someone to type, when I could run it.
    fn could_run(&self, sentence: &str) -> Option<String> {
        claims::command_to_type(sentence).filter(|c| is_a_line_of_bash(c))
    }

    /// Whoever presses it later runs it as the model's, and not as their own.
    pub(super) fn a_model_wrote(&self, line: &str) {
        let mut lines = self.models_lines.borrow_mut();
        lines.push_back(line.to_string());
        while lines.len() > 50 {
            lines.pop_front();
        }
    }

    /// Ask to do it myself, with what the answer said besides.
    fn offer_to_run(&mut self, session: &mut Session, command: &str, said: &str) -> Option<Reply> {
        let mut plan = Plan::new(
            t!("engine.should_i_do_that_for_you"),
            vec![command.to_string()],
        );
        plan.by_a_model = true;
        let (plan, _) = self.fit(session, plan).ok()?;
        if plan.assess().is_forbidden() {
            return None;
        }
        let shown = plan.commands.join("\n");
        let text = t!("engine.should_i_do_that_for_you_2", said = said);
        session.pending = Some(Pending::Plan(plan.clone()));
        Some(ask_permission(text.trim(), &plan, &self.here(session)).details(shown))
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

    /// Whether a sentence names a button or a menu that isn't known to be
    /// there: no app, no page of the settings, and nothing they said.
    fn names_what_i_cant_find(&self, sentence: &str, question: &str) -> bool {
        // Who asks for the way through an app gets what the model has read.
        if is_writing(question) || asks_for_the_way(question) {
            return false;
        }
        let names = claims::names_of_controls(sentence);
        if names.is_empty() {
            return false;
        }
        let asked = question.to_lowercase();
        let apps = (self.parts.apps)();
        let pages = (self.parts.panels)();
        names.iter().any(|name| {
            let low = name.to_lowercase();
            !asked.contains(&low)
                && !apps.iter().any(|app| app.name.to_lowercase() == low)
                && !pages.iter().any(|page| page.name.to_lowercase() == low)
        })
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
            .prompt_budget()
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
            let cost = tokens(said) + 4;
            if cost > budget {
                break;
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

    pub(super) fn chat(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        if let Some(reply) = self.looks_again(session, text, progress) {
            return reply;
        }
        let about = self.about(text);
        self.chat_with(session, text, about, progress)
    }

    /// The same, about TalkOS or Paco, whatever words were used.
    pub(super) fn chat_about(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        let near = self.facts_near(text);
        let by_word = match self.about(text) {
            Some(About::WithCanon(facts)) => facts,
            _ => String::new(),
        };
        let mut facts = self.facts_shown(&near);
        for fact in by_word.lines().take(3) {
            if !facts.iter().any(|f| f == fact) {
                facts.push(fact.to_string());
            }
        }
        facts.sort_by_key(|fact| !fact.starts_with("[system]"));
        let about = (!facts.is_empty()).then(|| About::WithCanon(facts.join("\n")));
        self.chat_with(session, text, about, progress)
    }

    fn facts_shown(&self, facts: &[String]) -> Vec<String> {
        let character = self.parts.memory.load_character_settings().ok();
        let character = character.and_then(|now| self.characters.get(&now.active_character));
        character.map_or(Vec::new(), |character| {
            about::shown(
                facts,
                &self.canon,
                character.character_canon(),
                &self.settings,
            )
        })
    }

    fn chat_with(
        &mut self,
        session: &mut Session,
        text: &str,
        about: Option<About>,
        progress: OnProgress,
    ) -> Reply {
        let reply = self.talk_it_over(session, text, about, progress);
        let reply = self.with_real_offers(session, text, reply, progress);
        self.asked_in_talk = reply
            .text
            .trim_end()
            .ends_with('?')
            .then_some(self.asked_so_far);
        reply
    }

    fn talk_it_over(
        &mut self,
        session: &mut Session,
        text: &str,
        about: Option<About>,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing("Thinking".into()));
        if about.is_none() {
            if in_manuals::may_be_in_them(text) {
                if let Some(reply) = self.ask_the_manuals(text, progress) {
                    return reply;
                }
            }
            if !is_about_the_computer(text) {
                if let Some(reply) = self.read_first(text, progress) {
                    return reply;
                }
            }
        }
        if let Some(reply) = self.does_not_know(text) {
            return self.offer_to_look(text, reply, progress);
        }
        // What never changes comes first, because the model reads that once.
        // What is only for this question goes in front of the question.
        let system = self.how_to_talk();
        let mut extra = format!(
            "It is {}.\n",
            chrono::Local::now().format(&said_at::by_the_clock("%A, %B %-d, %Y, %-I:%M %p"))
        );
        let facts = self.learned.for_prompt(text);
        if self.is_private() {
            extra.push_str(
                "This chat is private: it is thrown away when it ends. While it lasts, use \
                 everything that was said in it, as in any chat.\n",
            );
        }
        if self.helping {
            extra.push_str(match self.about_a_job {
                true => t!("front.a_job"),
                false => t!("front.helping"),
            });
        }
        extra.push_str(&abilities::for_prompt(text));
        extra.push_str(&same_name::for_prompt(text).unwrap_or_default());
        if about.is_none() && self.learned.brief() != Some(true) {
            extra.push_str(&shape::for_prompt(text, &self.settings.paco));
        }
        if let Some(About::WithCanon(facts)) = &about {
            extra.push_str(&format!(
                "This may be about TalkOS, the system you are part of, or about you. These facts \
                 are your canon: they are true, and those marked [system] win. Answer from them \
                 in your own voice, in a sentence or two. What they don't say about TalkOS or \
                 you, you don't know: say so instead of guessing. Give no command, and don't \
                 write {LOOK}.\n{facts}\n"
            ));
        }
        // Who asks him for help here gets it for this computer, and not for
        // any computer.
        let here = match self.helping {
            true => self.known_here(text, None),
            false => Vec::new(),
        };
        // For the cloud there is a second version, without what is theirs.
        let goes_out = !self.brain.keeps_it_here();
        let bare = extra.clone();
        if !facts.is_empty() {
            extra.push_str(&format!(
                "What you know about the user. Use it when it helps, without reciting \
                 it:\n{facts}\n"
            ));
        }
        if !here.is_empty() {
            let here: Vec<String> = here.into_iter().map(|(_, says)| says).collect();
            extra.push_str(&t!("front.read_here", facts = here.join("\n")));
        }
        let recalled = if about.is_none() && asks_about_their_life(text) {
            self.recall_talk(text)
        } else {
            Vec::new()
        };
        if !recalled.is_empty() {
            let lines: Vec<String> = recalled
                .iter()
                .map(|e| format!("{}:\n{}", e.origin, e.text))
                .collect();
            let part = format!(
                "This may be about something from earlier chats with the user. If one of these \
                 answers it, answer from it and say when that was. If none does, say you don't \
                 know.\n{}\n",
                lines.join("\n")
            );
            extra.push_str(&part);
        }
        // What just happened stands right above the question. It isn't kept
        // with the talk: next time something else may be the newest.
        let without = extra.clone();
        let room = (self.brain.prompt_budget() / 3).min(1600);
        let last = match about {
            None => self.just_happened(text, room),
            Some(_) => None,
        };
        if let Some(last) = &last {
            extra.push_str(&journal::redact(&last.text));
        }
        // A short line goes on from the one before. A small model loses that
        // when it has much to read first.
        let goes_on = self.way != super::front::Way::Rules
            && about.is_none()
            && recalled.is_empty()
            && last.is_none()
            && !self.helping
            && self.turns.len() > 2
            && text.split_whitespace().count() <= 8;
        let messages = match self.lean || goes_on {
            true => {
                let form = shape::for_prompt(text, &self.settings.paco);
                let form = [facts.as_str(), "\n", &form].concat();
                self.few_words_first(form.trim_end(), text)
            }
            false => self.with_what_was_said(&system, &extra, text, true),
        };
        // To the cloud it goes only when the question is about it, and after a
        // yes.
        let meant = last.filter(|last| last.is_meant);
        let out = goes_out.then(|| {
            let mut extra = format!(
                "{bare}What you know about the user, their files and earlier chats stays on their \
                 computer and isn't in here. If the answer needs that, say so in a few words.\n"
            );
            if let Some(last) = &meant {
                extra.push_str(&journal::redact(&last.text));
            }
            self.with_what_was_said(&system, &extra, text, false)
        });
        let goes = goes_out && meant.is_some();
        let put = messages.last().map(|m| m.content.clone());
        let put = put.map(|put| put.replacen(&extra, &without, 1));
        if let Some(turn) = self.turns.last_mut().filter(|t| t.role == "user") {
            turn.sent = put;
        }
        let question = Question {
            messages,
            out,
            ..Question::with(match goes {
                true => Carries::Theirs(vec![Personal(t!("engine.what_just_ran").into())]),
                false => Carries::OnlyTheirWords,
            })
        };
        let checks = about.is_none()
            && question.out.is_none()
            && !(!recalled.is_empty() || self.learned.knows_about(text))
            && !self.brain.thinks_there()
            && !is_about_the_computer(text)
            && sure::wants_a_fact(text);
        // Nobody should see the word that only says to go and look, and no
        // report of something that didn't happen, not even for a second.
        let mut held = String::new();
        let mut shown = false;
        let mut reply =
            self.finish_answer(session, question, false, false, &mut |step| match step {
                // What may turn out to be made up isn't shown yet.
                Progress::Text(_) if checks => {}
                Progress::Text(piece) if !shown => {
                    held.push_str(&piece);
                    let begun = claims::sentences(&held);
                    let whole = begun.len() > 1 || held.len() > 200;
                    let tells_the_way = claims::command_to_type(&held).is_some()
                        || !claims::names_of_controls(&held).is_empty();
                    if whole
                        && !tells_the_way
                        && !LOOK.starts_with(begun[0].trim())
                        && !unfounded(begun[0], text)
                    {
                        shown = true;
                        progress(Progress::Text(std::mem::take(&mut held)));
                    }
                }
                other => progress(other),
            });
        if reply.ok && told::wants_it_kept(text) && told::claims_to_keep(&reply.text) {
            self.log("WARN", "a promise to remember without a save, not said");
            return Reply::ask_back(t!("engine.i_havent_written_that_down_because"));
        }
        let said = claims::sentences(&reply.text);
        if reply.ok && !is_writing(text) {
            if said.iter().any(|s| claims::tells_what_ran(s)) {
                self.log("WARN", "commands from the model, not said");
                return self.commands(session, commands::Wish::List(Default::default()));
            }
            // Nobody looked, so now somebody does.
            if said.iter().any(|s| claims::says_all_is_well(s)) {
                self.log("WARN", "all is well, without a look: looking now");
                return self.as_mended(session, "how is my computer doing", progress);
            }
            if said.iter().any(|s| claims::tells_what_is_kept(s)) {
                self.log("WARN", "a guess about what is kept, not said");
                // On another question the rest of the answer still stands.
                let rest: Vec<&str> = said
                    .iter()
                    .copied()
                    .filter(|s| !claims::tells_what_is_kept(s))
                    .collect();
                if rest.is_empty() || my_data::asks_about_keeping(text) {
                    return self.what_i_do_know(text);
                }
                return Reply {
                    text: rest.join(" "),
                    ..reply
                };
            }
        }
        // Without a model, what I know by heart is still worth saying.
        if !reply.ok {
            let best = match &about {
                Some(About::WithCanon(facts)) => facts.lines().next(),
                _ => None,
            };
            if let Some((_, answer)) = best.and_then(|fact| fact.split_once("? ")) {
                return Reply::say(answer).for_anyone();
            }
            // And what the computer says about itself needs no model.
            if asks_how_it_is(text) && is_about_the_computer(text) {
                return self.work_on(session, Job::question(text), progress);
            }
        }
        // Nothing on this computer says who painted what, so a wish to look
        // here is only a model that lost its way.
        if reply.ok && checks && wants_to_look(&reply.text) {
            if let Some(short) = self.general_knowledge(text) {
                reply.text = short;
            } else if self.is_about_the_world(text) {
                reply.text = t!("sure.i_dont_know").to_string();
            }
        }
        if reply.ok && about.is_none() && wants_to_look(&reply.text) {
            return self.work_on(session, Job::question(text), progress);
        }
        // Said by a voice in the cloud, this would tell its maker something
        // about the user only when it repeats something of theirs.
        let own = std::iter::once(facts.as_str())
            .chain(recalled.iter().map(|e| e.text.as_str()))
            .chain(
                self.turns
                    .iter()
                    .filter(|t| t.private)
                    .map(|t| t.text.as_str()),
            )
            .any(|theirs| comes_from(&reply.text, theirs, text));
        reply.anyones = !own;
        if reply.ok {
            // Only what the answer took from it is a source.
            reply.evidence.extend(
                recalled
                    .iter()
                    .filter(|e| comes_from(&reply.text, &e.text, text))
                    .map(|e| e.origin.clone()),
            );
        }
        if reply.ok && (!self.is_talk || self.knows(text)) {
            if let Some(ability) = abilities::denied(text, &reply.text) {
                // Told to do it, so saying that I can is no answer.
                if is_told_to(text) {
                    return self.work_on(session, Job::new(text), progress);
                }
                self.log(
                    "WARN",
                    &format!("denied, though it can: {}", shorten(&reply.text, 200)),
                );
                return Reply {
                    source: reply.source,
                    took_ms: reply.took_ms,
                    ..Reply::say(t!(
                        "engine.yes_i_can_2",
                        replace = ability.what().replace("your", "my")
                    ))
                }
                .choice(ability.say, ability.say);
            }
        }
        // Talk doesn't look either, so a count or a find in it is made up. Then
        // it is time to really look.
        if reply.ok
            && about.is_none()
            && says_it_looked(&reply.text)
            && (might_be_an_order(text) || is_about_the_computer(text))
        {
            self.log(
                "WARN",
                &format!("not looked up, not said: {}", shorten(&reply.text, 200)),
            );
            let job = if might_be_an_order(text) {
                Job::new(text)
            } else {
                Job::question(text)
            };
            return self.work_on(session, job, progress);
        }
        if reply.ok && about.is_none() {
            let nothing_of_theirs = recalled.is_empty() && !is_about_the_computer(text);
            // An offer to look is mine to make, not the model's.
            // Nor is it for them to look it up somewhere else.
            let not_said = |s: &str| {
                looked_up::is_an_offer(s) || nothing_of_theirs && looked_up::is_homework(s)
            };
            let own = claims::without(&reply.text, not_said);
            if !own.is_empty() {
                reply.text = own;
            }
            if checks {
                // After a few things it didn't know, a model says so of all.
                let known = looked_up::admits_it(&reply.text)
                    .then(|| self.known_of_the_world(text))
                    .flatten();
                reply = match known {
                    Some(known) => Reply {
                        text: known.text,
                        ..reply
                    },
                    None if looked_up::admits_it(&reply.text) => reply,
                    None => self.if_it_is_sure(text, reply),
                };
                // What stands in this chat is no memory of the world.
                let said_here = self
                    .turns
                    .iter()
                    .any(|turn| turn.role == "user" && comes_from(&reply.text, &turn.text, text));
                if nothing_of_theirs && !said_here && !looked_up::admits_it(&reply.text) {
                    reply.credit = Some(t!("looked_up.from_memory").into());
                }
            }
            if nothing_of_theirs && looked_up::admits_it(&reply.text) {
                return self.offer_to_look(text, reply, progress);
            }
            if nothing_of_theirs {
                reply = self.may_be_old(text, reply);
            }
            return self.only_what_is_so(session, text, reply, progress);
        }
        reply
    }

    fn finish_answer(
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

pub(super) fn pick(text: &str, choices: &[Choice]) -> Option<String> {
    let lower = text.trim().trim_end_matches('.').to_lowercase();
    // What is written on a button can be typed as well.
    if let Some(choice) = choices.iter().find(|c| c.label.to_lowercase() == lower) {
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

/// A detail of what was just shown, and nothing that stands by itself.
fn says_how(text: &str) -> bool {
    const HOW: &[&str] = &[
        "with", "without", "use", "call", "name", "put", "only", "at", "in", "on", "under", "not",
        "rather", "for", "every",
    ];
    let words: Vec<String> = text
        .to_lowercase()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let short = words.len() <= 4 && text.contains(|c: char| c.is_ascii_digit());
    let first = words
        .first()
        .is_some_and(|word| HOW.contains(&word.as_str()));
    (1..=14).contains(&words.len())
        && !super::front::only_asks_all_along(text)
        && (short || first || super::asking::leans_on_the_last(text))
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

/// Whether it deletes, forgets or empties something.
fn takes_away(text: &str) -> bool {
    let low = format!(" {} ", text.to_lowercase());
    [
        "delete",
        "remove",
        "erase",
        "trash",
        "wipe",
        "clear",
        "empty",
        "forget",
        "get rid of",
        "uninstall",
        "kill",
        "cancel",
        "throw away",
        "overwrite",
        "replace",
    ]
    .iter()
    .any(|verb| low.contains(&format!(" {verb} ")))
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

/// "What did my aunt keep behind the mill?"
fn asks_about_their_life(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let asks = [
        "who", "what", "when", "where", "which", "why", "how", "did", "do", "does", "was", "were",
        "is", "are", "have", "had", "who's", "what's", "where's", "when's",
    ];
    let theirs = ["my", "we", "our", "i", "me", "us"];
    words.first().is_some_and(|w| asks.contains(w))
        && words.iter().any(|w| theirs.contains(w))
        && !low.starts_with("how do i ")
        && !is_about_the_computer(text)
}

/// Whether a change is about how the desktop writes the time.
fn is_the_clock(set: &Set) -> bool {
    matches!(&set.place, Place::Setting { key, .. } if key == "clock-format")
}

/// "When did they release it", "who was the first": what happened somewhere is
/// nothing to do, whatever else is in the sentence.
pub(super) fn asks_what_was(text: &str) -> bool {
    const HERE: &[&str] = &[
        "backup",
        "snapshot",
        "restart",
        "restarted",
        "reminder",
        "reminders",
        "timer",
        "talkos",
        "paco",
        "error",
        "errors",
        "slow",
        "updates",
        "crashed",
    ];
    if is_about_the_computer(text) {
        return false;
    }
    let low = text.trim().to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let [first, second, ..] = words.as_slice() else {
        return false;
    };
    ["who", "when", "where", "why", "how", "which"].contains(first)
        && ["did", "was", "were"].contains(second)
        && !words.iter().any(|w| {
            ["i", "you", "we", "my", "our", "your", "it", "this", "that"].contains(w)
                || HERE.contains(w)
        })
}

/// It asks something, with or without the mark for it.
fn ends_open(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    let first = low.split_whitespace().next().unwrap_or_default();
    low.ends_with('?')
        || [
            "who", "what", "when", "where", "which", "why", "how", "is", "are", "do", "does",
            "can", "should", "where's", "what's",
        ]
        .contains(&first)
}

pub(super) fn is_about_the_computer(text: &str) -> bool {
    let low = text.to_lowercase();
    THINGS_HERE.iter().any(|thing| {
        low.split(|c: char| !c.is_alphanumeric())
            .any(|w| w == *thing || w.strip_suffix('s') == Some(thing))
    })
}

const THINGS_HERE: &[&str] = &[
    "file",
    "folder",
    "directory",
    "directories",
    "document",
    "download",
    "computer",
    "laptop",
    "machine",
    "pc",
    "vm",
    "system",
    "os",
    "disk",
    "drive",
    "partition",
    "memory",
    "ram",
    "swap",
    "program",
    "process",
    "processes",
    "app",
    "application",
    "package",
    "desktop",
    "ubuntu",
    "linux",
    "kernel",
    "shell",
    "bash",
    "wifi",
    "network",
    "ip",
    "port",
    "firewall",
    "ssh",
    "vpn",
    "bluetooth",
    "screen",
    "monitor",
    "resolution",
    "cpu",
    "processor",
    "core",
    "gpu",
    "graphics",
    "driver",
    "battery",
    "fan",
    "temperature",
    "usb",
    "printer",
    "device",
    "keyboard",
    "mouse",
    "service",
    "user",
    "account",
    "login",
    "browser",
    "timezone",
    "boot",
    "uptime",
    "update",
    "installed",
    "install",
    "installation",
    "crash",
    "crashes",
    "log",
];

/// The model's way of saying that this has to be looked up.
pub(super) const LOOK: &str = "LOOK";

fn wants_to_look(answer: &str) -> bool {
    let says = answer.trim_matches(|c: char| !c.is_alphanumeric());
    says == LOOK
        || says.starts_with("LOOK\n")
        || says.ends_with(" LOOK")
        || says.ends_with("\nLOOK")
}

/// "When did I install this os?", "is ssh running here": about this one, not
/// about computers in general, and something to find out rather than to do.
pub(super) fn asks_about_this_computer(text: &str) -> bool {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let asks = [
        "what", "what's", "whats", "when", "where", "where's", "which", "who", "who's", "how",
        "is", "are", "do", "does", "did", "am", "was", "were", "has", "have",
    ];
    let here = ["this", "my", "here", "i", "our", "the"];
    let to_do = [
        "how do i ",
        "how can i ",
        "how to ",
        "how do you ",
        "how would i ",
        "how should i ",
    ];
    words.len() > 2
        && words.first().is_some_and(|w| asks.contains(w))
        && words.iter().any(|w| here.contains(w))
        && is_about_the_computer(&low)
        && !to_do.iter().any(|start| low.starts_with(start))
        && ![
            "should i",
            "do i need",
            "what does",
            "what is the difference",
            "the best",
            "do you",
        ]
        .iter()
        .any(|general| low.contains(general))
}

/// Whether an answer uses something from a passage that wasn't in the question.
fn comes_from(answer: &str, passage: &str, question: &str) -> bool {
    let asked = telling_words(question);
    let new: Vec<String> = telling_words(passage)
        .into_iter()
        .filter(|w| !asked.contains(w))
        .collect();
    overlap(answer, &new) > 0
}

/// The words in a question that say what it is about.
/// "What does this mean: ..." and "is this bad: ...", with what follows.
fn what_follows(text: &str) -> Option<(&str, &str)> {
    let (ask, what) = text.split_once(": ")?;
    let low = ask.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let asks = has(&["mean", "means", "meaning", "explain", "understand"])
        || has(&["is", "should"])
            && has(&["bad", "serious", "normal", "worry", "wrong", "problem"]);
    let what = what.trim().trim_matches(['"', '`']);
    (asks && !what.contains('\n') && words.len() <= 9 && what.split_whitespace().count() >= 3)
        .then_some((ask, what))
}

fn telling_words(question: &str) -> Vec<String> {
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

/// "I found 12 PDF files in your Documents folder."
///
/// Or the other way around: "I don't have access to your files", which it has,
/// one step further.
fn says_it_looked(answer: &str) -> bool {
    let low = answer.trim().to_lowercase().replace('\u{2019}', "'");
    let blind = [
        "don't have access to your",
        "do not have access to your",
        "can't access your",
        "cannot access your",
        "can't see your",
        "cannot see your",
        "can't see or",
        "unable to access your",
        "i can check your",
        "i can look in your",
        "i can look through your",
        "i can search your",
        "i can scan your",
    ];
    // Not a bank account or a calendar: those it really can't see.
    let here = [
        "file", "folder", "document", "download", "system", "computer", "memory", "disk", "process",
    ];
    let first = low.split(". ").next().unwrap_or(&low);
    if low.starts_with("i ")
        && blind.iter().any(|said| first.contains(said))
        && here.iter().any(|thing| first.contains(thing))
    {
        return true;
    }
    let sentence = low.split(['.', '!']).next().unwrap_or(&low);
    let looked = ["found", "counted", "checked", "searched", "looked", "see"];
    let says = ["i ", "i've ", "i have ", "i just "]
        .iter()
        .find_map(|start| sentence.strip_prefix(start))
        .and_then(|rest| rest.split_whitespace().next())
        .is_some_and(|word| looked.contains(&word));
    let about_files = [
        "file", "files", "folder", "folders", "pdf", "pdfs", "computer", "system",
    ]
    .iter()
    .any(|w| {
        sentence
            .split(|c: char| !c.is_alphanumeric())
            .any(|x| x == *w)
    });
    says && about_files
}

/// What the model needs to know to name an action.
fn how_to_understand() -> String {
    let actions: String = MODEL_ACTIONS
        .iter()
        .map(|a| match a.name {
            "setting" => format!(
                "- {}: {}. NAME is one of: {}\n",
                a.name,
                a.help,
                preferences::names()
            ),
            _ => format!("- {}: {}\n", a.name, a.help),
        })
        .collect();
    format!(
        "You turn what a person says to their Ubuntu computer into one action.\n{actions}\
         They type fast. Read through typos and wrong words, like \"form\" for \"from\".\n\
         request = what they said with the spelling fixed, as short as one of these when it \
         means the same: {known}\n\
         Keep names of files and people as they are, and add nothing they didn't say.\n\
         Answer with JSON only. Use chat when unsure.",
        known = abilities::sayings()
    )
}

/// "Which command shows my memory?" wants the command, and not a run of it.
fn wants_to_type(question: &str) -> bool {
    const WORDS: &[&str] = &[
        "command", "commands", "bash", "terminal", "shell", "type", "script",
    ];
    question
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| WORDS.contains(&w))
}

/// "How do I add a chart in Calc?"
fn asks_for_the_way(question: &str) -> bool {
    let low = question.to_lowercase();
    [
        "how do i",
        "how can i",
        "how to",
        "how would i",
        "where is",
        "where do i",
        "where can i",
    ]
    .iter()
    .any(|start| low.contains(start))
}

/// A sentence that isn't so: an act that nobody carried out, or a place to go
/// that doesn't exist.
fn unfounded(sentence: &str, question: &str) -> bool {
    !is_writing(question)
        && (claims::reports_an_act(sentence)
            || claims::tells_what_is_kept(sentence)
            || claims::tells_what_ran(sentence)
            || claims::judges_an_order(sentence, question)
            || claims::sends_away(sentence, question))
}

/// Something ran that does more than look.
/// The same for what TalkOS runs itself. Much of that only asks a program
/// that nobody can vouch for in general. These here change something.
fn only_reads(command: &str) -> bool {
    const CHANGE: &[&str] = &[
        "gsettings set",
        "gsettings reset",
        "wpctl set",
        "gio open",
        "gio launch",
        "gio trash",
        "gio set",
        "xdg-open",
        "xdg-mime default",
        "gnome-control-center",
        "gnome-extensions enable",
        "gnome-extensions disable",
        "bluetoothctl power",
        "bluetoothctl connect",
        "bluetoothctl disconnect",
        "nmcli radio wifi o",
        "nmcli connection up",
        "nmcli device connect",
        "playerctl play",
        "playerctl pause",
        "playerctl next",
        "playerctl previous",
        "playerctl stop",
        "MediaPlayer2.Player.",
        "MediaPlayer2.Quit",
        "MediaPlayer2.Raise",
        "loginctl",
        "SetBrightness",
        "Properties.Set",
        "lpoptions -d",
        "lp -",
        "talkos-overlay",
        "pkill",
        "kill ",
    ];
    // These have a way to change nothing.
    let tries = ["apt-get -s ", "snap refresh --time", "dpkg --audit"];
    if windows::only_looks(command) || tries.iter().any(|one| command.contains(one)) {
        return !CHANGE.iter().any(|verb| command.contains(verb));
    }
    if command.contains("org.talkos.Desktop.") {
        return false;
    }
    let looked = crate::core::exec::safety::assess(command);
    looked.risk <= Risk::Build
        || looked.unsure && !looked.sudo && !CHANGE.iter().any(|verb| command.contains(verb))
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
fn has_something_to_see(text: &str) -> bool {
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
        || own_parts::put(text).is_some()
        || matches!(understand(text), Some(Intent::NewChat))
        || private_chat::understand(text).is_some_and(|wish| wish != private_chat::Wish::Explain)
}

/// Told never to, a small model still ends with "Got it, Paco." now and then.
fn not_to_himself(text: &str) -> String {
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

/// Begins as a question or as small talk does.
pub(super) fn talks_or_asks(text: &str) -> bool {
    const BEGIN: &[&str] = &[
        "the",
        "a",
        "an",
        "there",
        "this",
        "that",
        "say",
        "what",
        "who",
        "whose",
        "why",
        "how",
        "when",
        "where",
        "which",
        "is",
        "are",
        "was",
        "were",
        "do",
        "does",
        "did",
        "can",
        "could",
        "would",
        "should",
        "will",
        "has",
        "have",
        "tell",
        "explain",
        "thanks",
        "thank",
        "thx",
        "hi",
        "hey",
        "hello",
        "yo",
        "good",
        "great",
        "nice",
        "cool",
        "wow",
        "lol",
        "haha",
        "ok",
        "okay",
        "yes",
        "no",
        "yeah",
        "nope",
        "sorry",
        "bye",
        "love",
        "guess",
        "imagine",
        "translate",
        "define",
    ];
    let first: String = text
        .trim()
        .chars()
        .take_while(|c| c.is_alphabetic())
        .collect::<String>()
        .to_lowercase();
    BEGIN.contains(&first.as_str())
}

/// "My cat eats at noon" asks for nothing, so there is nothing to get wrong.
pub(super) fn only_tells(text: &str) -> bool {
    const ABOUT: [&str; 12] = [
        "my", "our", "i", "i'm", "i've", "we", "we're", "he", "she", "they", "it", "it's",
    ];
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let first = low.split_whitespace().next().unwrap_or_default();
    ABOUT.contains(&first) && !low.ends_with('?') && !might_be_an_order(text)
}

/// "Is the wifi on", "which program listens here": wants to know something,
/// and nothing done about it. "Is it possible to..." is a wish all the same.
pub(super) fn asks_how_it_is(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    let begins = |starts: &[&str]| starts.iter().any(|s| low.starts_with(s));
    begins(&[
        "is ",
        "are ",
        "am ",
        "was ",
        "were ",
        "did ",
        "does ",
        "has ",
        "which ",
        "who ",
        "how many ",
    ]) && !begins(&[
        "is it possible",
        "is it ok",
        "is there a way",
        "is there any way",
        "are you able",
    ])
}

/// A wish with its reasons and its manners around it.
fn wishes_at_length(text: &str) -> bool {
    const WISHES: &[&str] = &[
        " please ",
        " i ask ",
        " i wish ",
        " i want ",
        " i need ",
        " i'd like ",
        " i would like ",
        " could you ",
        " can you ",
        " would you ",
        " will you ",
        " let me ",
        " make sure ",
        " i do not want ",
        " i don't want ",
        " i do not wish ",
    ];
    let words: Vec<String> = text
        .to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    let line = [" ", &words.join(" "), " "].concat();
    (meant::LONG + 1..=60).contains(&words.len())
        && !is_writing(text)
        && !asks_what_was(text)
        && (might_be_an_order(text) || WISHES.iter().any(|w| line.contains(w)))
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

/// Just a hello, with nothing in it to answer.
fn is_a_hello(text: &str) -> bool {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !["paco", "there", "talkos"].contains(w))
        .map(str::to_string)
        .collect();
    let said = words.join(" ");
    [
        "hello",
        "hi",
        "hey",
        "hiya",
        "yo",
        "hola",
        "howdy",
        "good morning",
        "morning",
        "good afternoon",
        "good evening",
        "buenos dias",
        "hello hello",
    ]
    .contains(&said.as_str())
}

fn is_an_investigation(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    [
        "find out why ",
        "figure out why ",
        "see why ",
        "check why ",
        "find out what's ",
        "look into why ",
    ]
    .iter()
    .any(|start| lower.starts_with(start))
}

fn is_file_work(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    let lower = ["please ", "can you ", "could you "]
        .iter()
        .fold(lower.as_str(), |l, polite| {
            l.strip_prefix(polite).unwrap_or(l)
        });
    let verb = lower.split_whitespace().next().unwrap_or_default();
    let names_files = [
        "file",
        "files",
        "folder",
        "folders",
        "downloads",
        "documents",
        "pictures",
    ]
    .iter()
    .any(|w| {
        lower
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word == *w)
    });
    // "make every file in Documents read only"
    let many = [" every ", " each ", " all "]
        .iter()
        .any(|w| lower.contains(w));
    let changes = [
        "make", "change", "set", "add", "give", "mark", "number", "copy", "move",
    ];
    names_files && many && changes.contains(&verb)
        || names_files
            && [
                "rename", "convert", "resize", "compress", "zip", "extract", "unzip", "merge",
                "split", "sort", "organize", "organise", "combine",
            ]
            .contains(&verb)
}

/// "Make the dock wobble when I touch it": the page is about the dock, and
/// nothing on it wobbles.
pub(super) fn wants_more_than(page: &panels::Panel, text: &str) -> bool {
    // What comes after these only says whose, where or when.
    const MORE_OF_IT: &[&str] = &["from", "for", "of", "in", "on", "when", "while", "at", "by"];
    let words = text.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '\''));
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    words
        .iter()
        .enumerate()
        .take_while(|(at, word)| *at < 2 || !MORE_OF_IT.contains(word))
        .map(|(_, word)| *word)
        .filter(|word| word.len() > 2 && !panels::knows(page, word))
        .any(super::sense::says_something_else)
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
        || goes_along::understand(text).is_some()
        || go_ahead::understand(text)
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

/// "How tall is it?/": a key beside the one they meant, right before Enter. In
/// a question it says nothing, and in Bash it may.
fn without_a_slip(text: &str) -> &str {
    let first = text.split_whitespace().next().unwrap_or_default();
    let first = first.to_lowercase();
    let asks = [
        "how", "what", "what's", "when", "where", "who", "who's", "why", "is", "are", "was",
        "were", "can", "could", "do", "does", "did", "will", "would", "should",
    ];
    let words = text.split_whitespace().count();
    let last = text.split_whitespace().last().unwrap_or_default();
    let bare = last.trim_end_matches(['/', '\\', ']', ';']);
    let a_place = text.contains('[')
        || bare.contains(['/', '~', '\\'])
        || !bare.contains(char::is_alphanumeric);
    match words > 2 && asks.contains(&first.as_str()) && !a_place {
        true => &text[..text.len() - (last.len() - bare.len())],
        false => text,
    }
}

pub(super) fn asks_how(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    [
        "how do i ",
        "how do you ",
        "how can i ",
        "how would i ",
        "how could i ",
        "how to ",
        "what command ",
        "which command ",
        "what's the command ",
        "what is the command ",
        "whats the command ",
        "give me a command ",
        "give me the command ",
    ]
    .iter()
    .any(|start| lower.starts_with(start))
}

fn only_looks(command: &str) -> bool {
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
    let number = env!("CARGO_PKG_VERSION");
    let installed = std::fs::metadata("/var/lib/dpkg/info/talkos.list")
        .and_then(|list| list.modified())
        .map(|time| chrono::DateTime::<chrono::Local>::from(time).format("%B %-d"));
    match installed {
        Ok(day) => t!("engine.talkos_installed_on", number = number, day = day),
        Err(_) => t!("engine.talkos", number = number),
    }
}

/// Named like something that holds a password or a key.
/// "Copy that", made of "make a copy of the lake pictures": what they named is
/// gone, and "that" would be something else.
fn forgets_the_name(said: &str, request: &str) -> bool {
    let points = |text: &str| {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| ["that", "this", "it", "them", "these", "those"].contains(&w))
    };
    points(request) && !points(said) && said.split_whitespace().count() > 4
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

    #[test]
    fn a_slip_before_enter_is_no_part_of_a_question() {
        for (typed, meant) in [
            (
                "how many harbors are there?/",
                "how many harbors are there?",
            ),
            ("who runs vell harbor/", "who runs vell harbor"),
            ("what is in ~/Documents/", "what is in ~/Documents/"),
            ("ls -d a b?/", "ls -d a b?/"),
            ("what is [this one]", "what is [this one]"),
            ("what is /", "what is /"),
        ] {
            assert_eq!(without_a_slip(typed), meant);
        }
    }

    /// What a question makes him look at himself, and what it may never do.
    #[test]
    fn a_look_of_his_own_is_told_from_a_change() {
        let looks = [
            "wpctl get-volume @DEFAULT_AUDIO_SINK@",
            "gsettings get org.gnome.desktop.interface color-scheme",
            "apt-get -s autoremove",
            "dpkg --audit",
            "apt list --upgradable 2>/dev/null",
            "pgrep -a 'apt|dpkg'",
            super::super::update_rows::LOOK,
        ];
        for look in looks {
            assert!(only_reads(look), "{look}: {:?}", safety::assess(look));
        }
        for change in [
            "wpctl set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ 40%",
            "gsettings set org.gnome.desktop.interface color-scheme prefer-dark",
            "gio open ~/Desktop",
            "gio trash ~/a.txt",
            "mkdir -p ~/new",
            "mv ~/a ~/b",
            "sudo snap refresh",
            "nmcli radio wifi off",
            "systemctl --user stop talkos-upkeep",
            "xdg-open https://example.org",
            &windows::act_command(7, "close"),
            &windows::place_command("top"),
        ] {
            assert!(!only_reads(change), "{change}");
        }
    }
}
