//! The TalkOS window.
//!
//! One line to type in, the newest answer right beside it, and older ones after
//! that. Pressing the
//! quick key again, or Escape, puts it away. The conversation lives in the
//! service, so closing the window loses nothing.

mod aloud;
mod ask_where;
mod by_tab;
mod drawn;
mod fences;
mod from_where;
mod in_sight;
mod look;
mod menu;
mod mic;
mod more;
mod on_air;
mod open_now;
mod pictures;
mod timers;
mod toggle;
mod what_he_read;
mod words;

use pictures::Which;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use talkos_core::t;

use iced::futures::channel::mpsc;
use iced::keyboard::{self, key};
use iced::widget::button::{self};
use iced::widget::{
    column, container, hover, mouse_area, operation, pin, row, scrollable, space, stack,
    text_editor, text_input, tooltip, Column,
};
use iced::{
    border, clipboard, event, mouse, window, Background, Color, Element, Event, Fill, Length,
    Padding, Point, Shadow, Shrink, Size, Subscription, Task, Theme,
};

use aloud::button;
use look::text;
use talkos_core::core::assistant::bash_or_talk;
use talkos_core::core::assistant::brain::Source;
use talkos_core::core::assistant::brought::AT_MOST;
use talkos_core::core::assistant::chats::ChatLine;
use talkos_core::core::assistant::dropped;
use talkos_core::core::assistant::help_menu::{ABOUT, HELP};
use talkos_core::core::assistant::matches::{Match, Matches, SUM};
use talkos_core::core::assistant::menu::{Icon, Menu};
use talkos_core::core::assistant::one_password::left;
use talkos_core::core::assistant::said_at::{self, Said, Things};
use talkos_core::core::assistant::schedule::notification;
use talkos_core::core::assistant::{read_in, save_it};
use talkos_core::core::assistant::{
    windows, Choice, FromWhere, InSight, Link, Progress, Reply, Status,
};
use talkos_core::core::exec::answers::Question;
use talkos_core::core::exec::one_bar;
use talkos_core::core::keys::{self, Secret};
use talkos_core::core::numbers::Marks;
use talkos_core::core::paths;
use talkos_core::core::settings::Settings;
use talkos_core::core::theme::{next_size, Corner, Notches, TimePart};
use talkos_service::client::{Client, NeverHeard, Now, PrivateOver, Updated, Welcome};
use talkos_service::off_disk::no_crash_report;
use talkos_service::protocol::{OnPlayer, OnTimer};
use toggle::{Asked, Press, Then};
use words::{words, Piece, Words};

/// How big it is the first time. After that it is as big as it was left.
const FIRST: Size = Size::new(880.0, 680.0);
const LEAST: Size = Size::new(480.0, 56.0);
/// Lower than this there is only room for the line to type in.
const SLIM: f32 = 130.0;
/// And lower than this the time stands beside that line, not above it.
const TIME_ABOVE: f32 = 74.0;
/// Lower than this an answer can't be read, so the window opens for it.
const TOO_LOW: f32 = 260.0;
/// How close to the edge a press resizes the window.
const EDGE: f32 = 6.0;
/// The edge that faces the rest of the screen, which is the one to pull.
const GRIP: f32 = 10.0;
const INPUT: &str = "say";
const MENU_LINE: &str = "asked in the menu";
/// Where they ask, on every page of it.
const MENU_ASK: &str = "ask in the menu";
/// More than this of a paste is folded into a small card.
const MANY_LINES: usize = 14;
const MANY_LETTERS: usize = 1500;
/// Nothing has this name, so giving it the keys takes them from the line.
const NOWHERE: &str = "nowhere";
const TALK: &str = "talk";
/// How long after the start the menu is read, before anyone asks for it.
const MENU_AHEAD: Duration = Duration::from_secs(3);
/// Closer than this to the newest message is there.
const NEAR: f32 = 24.0;
/// The pieces of one exchange, in the order they are read.
const ASKED: u8 = 0;
const ANSWER: u8 = 1;
/// An answer with code in it goes on from there.
const DETAILS: u8 = 200;
/// Where the pointer was last seen.
static POINTER: Mutex<Point> = Mutex::new(Point::ORIGIN);
static CTRL: AtomicBool = AtomicBool::new(false);
/// A program has the whole window and all the keys.
static DRAWN: AtomicBool = AtomicBool::new(false);
/// How long the size stays on the screen after it changed.
const SIZE_SHOWN: Duration = Duration::from_millis(1300);
/// Older exchanges than this many stay in the chat, not in the window.
const SHOWN: usize = 60;
/// Something pasted with up to so many lines is shown open at once.
const OPEN_LINES: usize = 20;
/// And so many of a longer one, in the chat.
const FOLDED_LINES: usize = 8;

fn main() -> iced::Result {
    let press = match std::env::args().nth(1).as_deref() {
        Some("--settings") => Press::Settings,
        Some("--here") => Press::Here(std::env::args().skip(2).collect()),
        Some("--say") => toggle::by_a_key(std::env::args().skip(2).collect::<Vec<_>>().join(" ")),
        Some("--restart") if !toggle::start_over() => return Ok(()),
        // A file that was opened with us, in Files.
        Some(file) if !file.starts_with("--") => Press::Here(std::env::args().skip(1).collect()),
        _ => Press::Key,
    };
    // A second press of the quick key closes the window that is open.
    let Some(presses) = toggle::first_or_tell(&press) else {
        return Ok(());
    };
    let presses = Arc::new(Mutex::new(Some(presses)));
    look::read();
    look::goes_with(look::of_the_desktop());
    iced::daemon(
        move || App::new(Arc::clone(&presses), &press),
        App::update,
        App::view,
    )
    .title(App::title)
    .subscription(App::subscription)
    .theme(App::theme)
    .scale_factor(|_, _| look::size())
    .run()
}

/// The smallest that the window gets: a line of words as big as they are now.
/// `again` is what still has to be made bigger by that.
fn least(again: f32) -> Size {
    Size::new(LEAST.width / look::size() * again, LEAST.height * again)
}

fn main_window() -> window::Settings {
    window::Settings {
        size: last_size().unwrap_or(FIRST),
        min_size: Some(least(look::size())),
        ..any_window()
    }
}

/// The desktop knows both by this name, and tells them apart by their titles.
fn any_window() -> window::Settings {
    window::Settings {
        position: window::Position::Centered,
        resizable: true,
        decorations: false,
        platform_specific: window::settings::PlatformSpecific {
            application_id: "talkos-overlay".to_string(),
            ..Default::default()
        },
        ..window::Settings::default()
    }
}

/// How far below its top the time ends, where the menu begins.
const BELOW_THE_TIME: f32 = 36.0;
/// A hand is never quite still. This far is a move.
const A_MOVE: f32 = 3.0;
/// What the arrow to the next desktop needs.
const ARROW: f32 = 34.0;

/// How wide a picture beside the time is.
const BESIDE: f32 = 28.0;
/// A press on the time takes the keys from the menu, which closes it. The same
/// press isn't meant to open it again.
const SAME_PRESS: Duration = Duration::from_millis(400);

/// How a line comes to him.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    Typed,
    /// A command from further up, which may need the folder that it ran in.
    Again,
    /// A button of the settings window. Its words are ours, so nobody has to
    /// read them.
    Pressed,
}

#[derive(Debug, Clone)]
enum Message {
    /// Shift and Tab.
    BackTab,
    /// What can be pressed in the window, to go on to the next, or back.
    Reached(Vec<aloud::Piece>, bool),
    /// The same, to press the one that the keys are on.
    PressIt(Vec<aloud::Piece>),
    /// The usual size. A look that nobody can read goes back as well.
    UsualLook,
    /// Bigger letters, or smaller ones.
    Zoom(bool),
    /// The wheel, while Ctrl is held.
    Wheel(mouse::ScrollDelta),
    /// Ctrl went down or up.
    Ctrl(bool),
    /// The size was shown long enough.
    ZoomSeen,
    /// A moment after the letters got their so-manieth size.
    SettleSize(u32),
    Connected(Result<(Shared, Arc<Welcome>), String>),
    Typed(String),
    Matched(Matches),
    Send,
    /// A command from further up, once more.
    RunAgain(String),
    Say(String),
    /// Said while something ran, and what there is to say about that already.
    Aside(String, Option<Box<Reply>>),
    /// What he adds to the hello, and what is worth saying to it.
    ByTheWay(String, Vec<String>),
    Progress(Progress),
    /// A picture for an answer, small, or none when it can't be read.
    Picture(String, Option<in_sight::Small>),
    Answered(Result<(Box<Reply>, Status), String>),
    /// The service is a newer version than this window. With what was said, if
    /// that may be handed on.
    Outdated(Option<String>),
    Key(keyboard::Key),
    /// Time has passed, and this is how far things are.
    Tick(Box<Now>),
    /// To what a running command asked.
    Answer(String),
    /// A button beside a timer.
    OnTimer(i64, OnTimer),
    /// A button beside what plays.
    OnPlayer(OnPlayer),
    /// What the password opened is closed.
    LockNow,
    /// About the program that has the window: news of it, a key and the wheel
    /// for it, how many letters fit, and an end to it.
    FromDrawn(drawn::News),
    DrawnKey(keyboard::Key, Option<String>, keyboard::Modifiers),
    DrawnWheel(bool),
    DrawnFits(usize, usize),
    DrawnPaste(Option<String>),
    CloseDrawn,
    /// Files are held over the window, or not any more.
    Over(Option<Vec<String>>),
    /// Something that one of the windows is told, and which.
    From(window::Id, Box<Message>),
    /// This window is there.
    Opened,
    /// And gone.
    Gone,
    /// Whether this window has the keys.
    Focused(bool),
    Stray(String),
    /// Backspace, likewise.
    Rub,
    /// Pressed on the top line, and let go.
    Hold(bool),
    /// The pointer moves over it. While it's pressed, the window comes along.
    Moves(Point),
    Drag,
    /// Pressed on an edge.
    Pull(window::Direction),
    Resized(Size),
    /// Whether it fills the screen, and what the desktop has around it then.
    Fills(bool, Around),
    /// To the desktop right of his own, or left of it.
    ToASide(bool),
    /// F11, and a double click on the top line.
    Fill(&'static str),
    /// The side of the screen that the window belongs to, if any.
    Placed(Option<String>),
    /// How big letters are on the whole desktop, and whether it has strong
    /// contrast.
    Desktop((f32, bool)),
    /// The left button went down, or up again.
    Pressed,
    Released,
    /// The right button, and where.
    Menu(Point),
    CopySelected,
    /// One piece of text, or only the command in it.
    Copy(Piece),
    /// All of a long output, and only its end again.
    ShowAll(i64),
    /// All pages that an answer rests on, and only the first of them again.
    Sources(i64),
    /// What the model read for an answer: the button under it and all behind it.
    Read(what_he_read::Step),
    SelectAll,
    /// Ctrl+R, for a command that ran before. Once more goes further back.
    SearchBack,
    /// One of them into the line, to be changed first.
    TakeInTheLine(String),
    /// Ctrl+V outside the line, or from the menu.
    Paste,
    /// What was copied, from the menu of the taco in the dock.
    FromTheTaco(Option<String>, Then),
    /// Typed over another desktop, for him to do meanwhile.
    AskedElsewhere(Asked),
    /// What the line would hold with what was just pasted.
    PastedInto(String),
    /// What the keys and the mouse do in the box for messages.
    Edit(text_editor::Action),
    /// All of a long paste, or the first line of it.
    Unfold,
    /// What is on the clipboard, and what the line would hold.
    Clip(Option<String>, Option<String>),
    /// Whether a copied picture is on its way.
    PictureComes(bool),
    DropBlock,
    /// The x on a picture above the typing line.
    TakeOff(String),
    /// "Copied" has been there long enough.
    CopiedIsOld,
    Scrolled(scrollable::Viewport),
    ToNewest,
    NoMenu,
    /// Pressed on the time: open what can be set, or close it.
    Settings,
    /// One of the pictures beside the time, and whether to ask where it goes.
    Beside(Corner, bool),
    /// The same question in the menu, by its number.
    Where(usize),
    /// From the list of apps: opens it, and never closes it.
    OnlySettings,
    /// Files that were let go over TalkOS.
    Here(Vec<String>),
    /// The mic beside the line.
    Mic,
    SettingsAre(Result<Menu, String>),
    /// While the menu is open: something may have changed elsewhere.
    LookAgain,
    StillAre(Menu),
    /// One of its sentences, to be done right there.
    Pick(String),
    Picked(Result<(Box<Reply>, Status, Menu), String>),
    /// The service went away in the middle of it.
    CutOff {
        /// The words to ask with once more.
        again: Option<String>,
        /// It may have done something with it.
        heard: bool,
    },
    FoundAgain(Result<(Shared, Arc<Welcome>), Gone>),
    /// The same, and the answer is read right there.
    Show(String),
    /// Said in the chat, so the menu gets out of its way.
    FromMenu(String),
    /// More of the chats from before, in the list itself.
    OlderChats,
    /// The date was pressed: Ubuntu's own calendar, and not a word about it.
    Calendar,
    /// A box in the menu, by its word.
    TickBox(String),
    /// A page behind one of its tabs.
    Page(String),
    /// Put it into the line, for them to change or send.
    Write(String),
    /// In the line of the menu.
    TypedThere(String),
    AskThere,
    /// From an answer or a page to where it was opened.
    Back,
    CloseSettings,
    /// The keys went somewhere else a moment ago.
    StillAway(u32),
    /// Whether the desktop moves things about.
    Still(bool),
    /// The line swells once when it begins to wait for someone.
    Swell,
    /// A folder that was chosen in the desktop's own box, if one was.
    /// With the words for it.
    Chosen(Option<String>, bool),
    /// One of the names in the menu was pressed.
    Tab(usize),
    /// One of the small pictures in its corner.
    Icon(usize),
    /// Put away what one of them dropped down.
    Up,
    /// The wheel over the volume, so many lines up.
    Louder(f32),
    /// The wheel stood still for a moment. The number says which moment.
    LoudEnough(u32),
    /// The small "i" beside the name of a setting.
    Explain(usize),
    /// It was read: pressed somewhere else.
    Explained(usize),
    /// The slider is held here.
    Slide(menu::Slid, usize),
    SlideDone,
    /// From someone who hears the window.
    Heard(aloud::Wants),
    /// More of what was said before.
    Earlier,
    /// All of something long that they wrote, or only its beginning again.
    AllAsked(i64),
    /// Everything that is in the window now, to be told to them.
    Seen(Vec<aloud::Piece>),
    /// The next minute began.
    Older,
    Close,
}

/// The line to the service, handed to a thread for the length of a request.
#[derive(Clone)]
struct Shared(Arc<Mutex<Client>>);

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Shared")
    }
}

#[derive(Default)]
struct App {
    client: Option<Shared>,
    greeting: String,
    /// Something in the greeting has to be seen, and wasn't yet.
    unseen: bool,
    suggestions: Vec<String>,
    /// A program that draws on the whole window.
    drawn: Option<drawn::Drawn>,
    status: Status,
    input: String,
    /// The same text with its lines and the place where the next letter goes.
    /// Never a password or a key.
    editor: text_editor::Content,
    /// What is in there now reads as Bash.
    in_bash: bool,
    lines: usize,
    unfolded: bool,
    /// What was pasted is a command, and no text.
    block_runs: bool,
    /// Where the text goes while it is typed, to be matched.
    typing: Option<std::sync::mpsc::Sender<Typed>>,
    /// Ctrl+R: the line looks for a command that ran before.
    searches: bool,
    matches: Matches,
    /// The match that Enter takes. None means the text itself.
    picked: Option<usize>,
    /// The conversation before the newest answer, oldest first.
    past: Vec<Exchange>,
    /// What was asked, shown with the answer.
    asked: String,
    /// The number of the newest exchange, and when it began.
    number: i64,
    at: Option<i64>,
    selection: words::Shared,
    copied: Option<Piece>,
    /// Whose long output is open.
    all_shown: Option<i64>,
    /// The answer that shows all pages it rests on.
    sources_shown: Option<i64>,
    /// The answer whose "What I read" is open.
    read: what_he_read::Opened,
    /// How many of the exchanges before are drawn.
    shown: usize,
    /// Something long that they wrote, shown to its end.
    all_asked: Option<i64>,
    /// Ctrl is held, so the wheel is for the size.
    ctrl: bool,
    notches: Notches,
    /// How often the letters got another size, and how high a slim window was
    /// before that.
    resized: u32,
    slim_was: Option<f32>,
    /// When the size changed, to show it for a moment.
    zoomed: Option<Instant>,
    /// Where the pointer was in the talk, to stay there with another size: the
    /// share of all that is above it, and how far down in the window it is.
    hold: Option<(f32, f32)>,
    talk_view: Option<scrollable::Viewport>,
    /// The menu of the right button, open here.
    menu: Option<Point>,
    /// The window with the conversation, and the one with the menu in front of
    /// it, which has its own size however slim the first one is.
    window: Option<window::Id>,
    /// The top line is pressed, and where the pointer was at first. Only a
    /// real move takes the window along, or a double click would never come.
    held: Option<Option<Point>>,
    fills: bool,
    /// The question whether it fills the screen is out, and whether the size
    /// changed again since. Pulled at a side, it does with every picture.
    asks_the_size: Option<bool>,
    around: Around,
    menu_window: Option<window::Id>,
    /// How big the menu was asked to be, and with which size of the letters.
    menu_size: Option<(iced::Size, f32)>,
    menu_closed: Option<(Instant, Option<Corner>)>,
    /// What can be set, while that is open.
    settings: Option<menu::Open>,
    /// The part of it that was in sight last.
    last_tab: String,
    /// What the menu had the last time, so that it opens at once. How things
    /// are now is a moment behind.
    last_menu: Option<Menu>,
    /// F1 was pressed before there was a menu, and this part of it opens.
    helps_with: Option<&'static str>,
    /// The answer that comes next was asked for in the line of the menu.
    asked_there: bool,
    /// Counts what the wheel does over the volume.
    scrolled_at: u32,
    /// The answer to what was picked is shown there.
    shows: bool,
    /// Until then the menu stays, wherever the keys are: what was picked there
    /// moves or opens windows.
    menu_stays: Option<Instant>,
    /// Counts how often the keys left the menu.
    left: u32,
    /// The button that has the keys, so Enter presses it.
    on_a_button: Option<by_tab::Stop>,
    /// Several pasted lines, which wait beside the line until Enter.
    block: Option<String>,
    /// How far the view is from the newest message.
    away: f32,
    /// Someone reads further back while an answer comes in. Then the view
    /// holds on to the other end, so nothing moves under their eyes.
    reading: bool,
    /// An answer came in out of view.
    news: bool,
    /// The answer as it arrives.
    streaming: String,
    /// Busy with a press beside the talk, like the page that an answer is
    /// from. What stands there stays.
    picks: bool,
    doing: Option<String>,
    reply: Option<Reply>,
    busy: bool,
    /// The same, for the thread that asks how far things are.
    waiting: Arc<AtomicBool>,
    now: Now,
    ticks: usize,
    /// The desktop is told to move nothing about, and then nothing here does.
    still: bool,
    /// The question on the screen, and since when.
    question: Option<(Question, Instant)>,
    /// The last one that has its answer.
    answered: u64,
    /// A password was asked for, so whatever is typed until the command goes
    /// on may belong to it.
    after_a_secret: bool,
    /// When that was answered, and what the command had printed by then.
    answered_at: Option<(Instant, String)>,
    /// What was in the line when the question came.
    kept: String,
    focused: bool,
    said: Vec<String>,
    /// Those in the answers, once they are read.
    pictures: in_sight::Pictures,
    /// Said while the window was still opening. It goes first.
    early: Option<String>,
    /// The service is being looked for.
    finding: bool,
    /// Let go over TalkOS before it could take it.
    landed: Option<Vec<String>>,
    /// Pictures above the typing line, which go along with the next words.
    with_it: Vec<InSight>,
    /// What was asked from other desktops and waits for its turn.
    to_do: std::collections::VecDeque<Asked>,
    /// Those that went along with what was asked last.
    brought: Vec<InSight>,
    /// Held over the window right now.
    over: Option<Vec<String>>,
    asked_is_a_file: bool,
    /// Something was pressed that can't go on yet, and this says so.
    not_yet: Option<&'static str>,
    /// Changes when a lot of what is seen changes, so all of it is drawn.
    turned: bool,
    /// Asked about what runs, while it runs, and the answer.
    asides: Vec<(String, Reply)>,
    /// Said while something else ran. It goes out when that is over.
    then: Option<String>,
    /// The time was pressed, and the menu is on its way.
    menu_comes: bool,
    /// Opened from "TalkOS settings".
    settings_first: bool,
    /// Pressed beside the time, for when the menu is there.
    /// Pressed in the menu while something else was still being done.
    picked_next: Option<(String, bool)>,
    /// How far back the up arrow has gone.
    back: usize,
    /// How big the window is now, once it is known.
    size: KeptSize,
    /// The side of the screen that it belongs to, if any.
    side: Option<String>,
    /// A slim window that opened for an answer.
    opened: bool,
    /// What someone hears who can't see it, and what was said to them last.
    voice: aloud::Voice,
    told: Told,
    /// The window is being gone through for them, and changed since.
    looks: bool,
    changed: bool,
}

/// What was read out by itself, because it came without a key being pressed.
#[derive(Default)]
struct Told {
    greeting: String,
    answer: (i64, String),
    question: u64,
    not_yet: Option<&'static str>,
    picked: String,
    in_the_menu: String,
    /// What it is doing, and when that was said.
    doing: Option<(String, Instant)>,
}

/// Between two sentences about how far something is.
const HOW_FAR: Duration = Duration::from_secs(10);

/// What to say as soon as the window is there.
const SAY_FIRST: &str = "TALKOS_SAY_FIRST";
/// The version of the window that this one took the place of.
const OPENED_AGAIN: &str = "TALKOS_OPENED_AGAIN";

/// Become the version that is installed now. Returns when that isn't possible.
fn open_again(words: Option<String>) {
    use std::os::unix::process::CommandExt;
    // The same version again would go round in circles. A window that stays
    // open for weeks may see one update after the other.
    const MINE: &str = env!("CARGO_PKG_VERSION");
    if std::env::var(OPENED_AGAIN).is_ok_and(|before| before == MINE) {
        return;
    }
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    // An update puts a new file in this place, and the old one, which this
    // process still runs, is called deleted.
    let path = me.to_string_lossy();
    let path = path.strip_suffix(" (deleted)").unwrap_or(&path);
    toggle::make_room();
    let error = std::process::Command::new(path)
        .env(SAY_FIRST, words.unwrap_or_default())
        .env(OPENED_AGAIN, MINE)
        .exec();
    eprintln!("talkos-overlay: can't open the new version: {error}");
}

/// Why the service can't be found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gone {
    /// This window is of the version before.
    Updated,
    Lost,
}

/// "Yes", or "keep" for something that is there already to be looked at.
fn is_a_yes(choice: &talkos_core::core::assistant::Choice) -> bool {
    ["yes", "keep"].contains(&choice.say.as_str())
}

/// Written down when the window closes, however that happens.
#[derive(Default)]
struct KeptSize {
    was: Option<Size>,
    /// The size of the letters then. With another one the window holds more or
    /// less, and nobody says so.
    letters: f32,
}

impl KeptSize {
    fn keep(&mut self, size: Size) {
        self.was = Some(size);
        self.letters = look::size();
    }

    fn now(&self) -> Option<Size> {
        let by = self.letters / look::size();
        self.was
            .map(|size| Size::new(size.width * by, size.height * by))
    }
}

impl Drop for KeptSize {
    fn drop(&mut self) {
        if let Some(size) = self.now() {
            keep_size(size);
        }
    }
}

/// How big the window was is not about the user, so it is with the settings.
fn size_file() -> std::path::PathBuf {
    paths::config_dir().join("window")
}

fn last_size() -> Option<Size> {
    let text = std::fs::read_to_string(size_file()).ok()?;
    let (width, height) = text.trim().split_once('x')?;
    let size = Size::new(width.parse().ok()?, height.parse().ok()?);
    let fits = (LEAST.width..=8000.0).contains(&size.width)
        && (LEAST.height..=8000.0).contains(&size.height);
    fits.then_some(size)
}

fn keep_size(size: Size) {
    let text = format!("{}x{}", size.width.round(), size.height.round());
    // Not worth a word when it fails: next time it has the usual size.
    let _ = std::fs::create_dir_all(paths::config_dir());
    let _ = std::fs::write(size_file(), text);
}

/// There when the clock counted to 24 the last time, so that the window begins
/// with the right one.
fn clock_file() -> std::path::PathBuf {
    paths::config_dir().join("clock-24")
}

fn keep_clock(counts_to_24: bool) {
    let file = clock_file();
    // Not worth a word when it fails: then it's right a moment later.
    let _ = match counts_to_24 {
        true if !file.exists() => std::fs::write(file, ""),
        false if file.exists() => std::fs::remove_file(file),
        _ => Ok(()),
    };
}

/// Enter sends and Shift+Enter begins a new line. What is a key for the
/// window, like Escape or Ctrl and +, isn't typed.
fn keys_in_the_box(press: text_editor::KeyPress) -> Option<text_editor::Binding<Message>> {
    use text_editor::Binding;
    if !matches!(press.status, text_editor::Status::Focused { .. }) {
        return None;
    }
    let held = press.modifiers;
    match press.key.as_ref() {
        keyboard::Key::Named(key::Named::Enter) if held.shift() => Some(Binding::Enter),
        keyboard::Key::Named(key::Named::Enter) => Some(Binding::Custom(Message::Send)),
        keyboard::Key::Named(key::Named::Escape | key::Named::Tab) => None,
        keyboard::Key::Character("v" | "V") if held.command() => {
            Some(Binding::Custom(Message::Paste))
        }
        keyboard::Key::Character("0" | "+" | "=" | "-") if held.command() => None,
        // As in any terminal.
        keyboard::Key::Character("r" | "R") if held.control() => {
            Some(Binding::Custom(Message::SearchBack))
        }
        keyboard::Key::Character("w") if held.control() => Some(Binding::Sequence(vec![
            Binding::Select(text_editor::Motion::WordLeft),
            Binding::Backspace,
        ])),
        keyboard::Key::Character("u") if held.control() => Some(Binding::Sequence(vec![
            Binding::Select(text_editor::Motion::Home),
            Binding::Backspace,
        ])),
        _ if held.logo() => None,
        _ => Binding::from_key_press(press),
    }
}

/// What is looked up while somebody types.
enum Typed {
    New(String),
    /// Among the commands that ran, and whether the clock counts to 24.
    Earlier(String, bool),
}

/// Something said, and what came back.
#[derive(Debug, Clone, Default)]
struct Exchange {
    number: i64,
    at: Option<i64>,
    asked: String,
    answer: String,
    details: Option<String>,
    /// All of them, when those are only the end.
    all_details: Option<String>,
    /// What was asked is a command.
    bash: bool,
    /// Files that were dropped.
    file: bool,
    /// Pictures that they put beside it.
    brought: Vec<InSight>,
    /// The model in the cloud that answered. This stays in sight.
    cloud: Option<String>,
    pictures: Vec<InSight>,
    /// Where it is from, which stays in sight too.
    credit: Option<String>,
    /// The pages on the web that it rests on.
    from_where: Vec<FromWhere>,
    /// What can still be done with the thing it showed.
    choices: Vec<Choice>,
    /// What stood on the other buttons, and which of them was taken.
    offered: Vec<String>,
    picked: Option<String>,
    /// The number under which it is kept what was read for it.
    read: Option<i64>,
    /// What changed with it, in a line of our own.
    changed: Option<String>,
}

/// A line of his that nobody answered, and that the hello on top says too.
fn is_the_hello(last: &Exchange, greeting: &str) -> bool {
    last.asked.is_empty() && !last.answer.is_empty() && greeting.ends_with(last.answer.trim())
}

/// The whole window takes what is held over it, and says what that does.
fn held_over(files: &[String], slim: bool) -> Element<'_, Message> {
    let (what, then) = dropped::held(files);
    let picture = |which, size| pictures::draw_at(size, which, look::accent());
    let inside: Element<'_, Message> = match slim {
        true => row![picture(Which::Paper, 20.0), text(what).size(16)]
            .spacing(12)
            .align_y(iced::Center)
            .into(),
        false => column![
            row![picture(Which::Paper, 40.0), picture(Which::Folder, 40.0)].spacing(18),
            text(what).size(24).color(look::ink()),
            text(then).size(15).color(look::faint()),
        ]
        .spacing(14)
        .align_x(iced::Center)
        .into(),
    };
    container(inside)
        .center(Fill)
        .padding(20)
        .style(|_| container::Style {
            background: Some(Background::Color(Color {
                a: 0.94,
                ..look::paper()
            })),
            border: border::rounded(14).width(3).color(look::accent()),
            ..container::Style::default()
        })
        .into()
}

/// What the keys say, in whichever window.
fn typed_or_moved(event: Event, status: event::Status) -> Option<Message> {
    match event {
        Event::Mouse(mouse::Event::CursorMoved { position }) => {
            // Only noted, for a menu that may open here.
            if let Ok(mut at) = POINTER.lock() {
                *at = position;
            }
            None
        }
        Event::Keyboard(keyboard::Event::ModifiersChanged(held)) => {
            let ctrl = held.command();
            (CTRL.swap(ctrl, Ordering::Relaxed) != ctrl).then_some(Message::Ctrl(ctrl))
        }
        Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            text,
            modifiers,
            ..
        }) if DRAWN.load(Ordering::Relaxed) => Some(Message::DrawnKey(
            key,
            text.map(|t| t.to_string()),
            modifiers,
        )),
        Event::Mouse(mouse::Event::WheelScrolled { delta }) if DRAWN.load(Ordering::Relaxed) => {
            let up = match delta {
                mouse::ScrollDelta::Lines { y, .. } | mouse::ScrollDelta::Pixels { y, .. } => y,
            };
            (up != 0.0).then_some(Message::DrawnWheel(up > 0.0))
        }
        Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            text,
            modifiers,
            repeat,
            ..
        }) => {
            let own = status == event::Status::Ignored;
            // Holding it down is not saying yes to what comes next.
            if repeat && matches!(key, keyboard::Key::Named(key::Named::Enter)) {
                return None;
            }
            match (key, text) {
                (keyboard::Key::Character(c), _) if modifiers.command() => match c.as_str() {
                    "0" => Some(Message::UsualLook),
                    "+" | "=" => Some(Message::Zoom(true)),
                    "-" => Some(Message::Zoom(false)),
                    "c" | "C" => Some(Message::CopySelected),
                    "a" if own => Some(Message::SelectAll),
                    "r" if own => Some(Message::SearchBack),
                    "v" | "V" if own => Some(Message::Paste),
                    _ => None,
                },
                // Typing goes to the line even after a click elsewhere.
                (keyboard::Key::Character(_), Some(text)) if own => {
                    Some(Message::Stray(text.to_string()))
                }
                // No line has the keys, so one has to be found for these too.
                (keyboard::Key::Named(key::Named::Space), _) if own => {
                    Some(Message::Stray(" ".to_string()))
                }
                (keyboard::Key::Named(key::Named::Backspace), _) if own => Some(Message::Rub),
                (keyboard::Key::Named(key::Named::Tab), _) if modifiers.shift() => {
                    Some(Message::BackTab)
                }
                (key, _) => Some(Message::Key(key)),
            }
        }
        _ => None,
    }
}

impl App {
    fn new(
        presses: Arc<Mutex<Option<mpsc::UnboundedReceiver<Press>>>>,
        press: &Press,
    ) -> (Self, Task<Message>) {
        let connect = in_background(|send| {
            let client = Client::open(&paths::socket_path(), Some(paths::home_dir()));
            send(Message::Connected(client.map(|(client, welcome)| {
                (Shared(Arc::new(Mutex::new(client))), Arc::new(welcome))
            })));
        });
        // Typing has a line of its own to the service, and only the newest text
        // is worth an answer.
        let (typing, typed) = std::sync::mpsc::channel::<Typed>();
        let matching = in_background(move |send| {
            let mut client = None;
            while let Ok(mut text) = typed.recv() {
                while let Ok(newer) = typed.try_recv() {
                    text = newer;
                }
                if client.is_none() {
                    client = Client::for_typing(&paths::socket_path()).ok();
                }
                let found = client.as_mut().map(|client| match &text {
                    Typed::New(text) => client.typing(text),
                    Typed::Earlier(text, to_24) => client.earlier(text, *to_24),
                });
                match found {
                    Some(Ok(matches)) => send(Message::Matched(matches)),
                    _ => client = None,
                }
            }
        });
        // Something may still run from before, and then the hello waits for it.
        let waiting = Arc::new(AtomicBool::new(true));
        let watching = in_background({
            let waiting = Arc::clone(&waiting);
            move |send| watch(&waiting, send)
        });
        let presses = presses.lock().ok().and_then(|mut p| p.take());
        let toggles = presses.map_or_else(Task::none, |presses| {
            Task::stream(presses).map(|press| match press {
                Press::Key => Message::Close,
                Press::Settings => Message::OnlySettings,
                Press::Here(files) => Message::Here(files),
                Press::Over(files) => Message::Over(files),
                Press::Say(words) => Message::Say(words),
                Press::Write(words) => Message::FromTheTaco(Some(words), toggle::Then::Wait),
                Press::Paste(text, then) => Message::FromTheTaco(text, then),
                Press::Ask(asked) => Message::AskedElsewhere(asked),
                Press::Nothing => Message::Opened,
            })
        });
        // From the window before the update, which couldn't do it any more.
        let early = std::env::var(SAY_FIRST).ok().filter(|w| !w.is_empty());
        std::env::remove_var(SAY_FIRST);
        let early = match press {
            Press::Say(words) => Some(words.clone()),
            _ => early,
        };
        let (window, opening) = window::open(main_window());
        let (voice, hears) = aloud::Voice::begin();
        let app = Self {
            window: Some(window),
            greeting: t!("window.one_moment").to_string(),
            unseen: false,
            early,
            finding: true,
            last_menu: None,
            helps_with: None,
            asked_there: false,
            settings_first: *press == Press::Settings,
            picked_next: None,
            with_it: Vec::new(),
            to_do: Default::default(),
            brought: Vec::new(),
            landed: match press {
                Press::Here(files) => Some(files.clone()),
                _ => None,
            },
            typing: Some(typing),
            searches: false,
            waiting,
            voice,
            drawn: None,
            status: Status {
                counts_to_24: clock_file().exists(),
                ..Status::as_set(&Settings::load().unwrap_or_default())
            },
            shown: SHOWN,
            input: match press {
                Press::Write(words) => words.clone(),
                _ => String::new(),
            },
            ..Self::default()
        };
        (
            app,
            Task::batch([
                opening.map(|_| Message::Opened),
                hears.map(Message::Heard),
                connect,
                toggles,
                matching,
                watching,
                ask_for_the_side(),
                dress_the_bar(),
                ask_whether_to_keep_still(),
                operation::focus(INPUT),
            ]),
        )
    }

    /// The extension finds the menu by this, and the time that it belongs to:
    /// how far that is from the left, and where it ends.
    fn title(&self, id: window::Id) -> String {
        match self.menu_window == Some(id) {
            true => {
                let size = self.size.now().unwrap_or(FIRST);
                // In a slim window the time is at the end of the line.
                let (_, right) = look::beside_the_time();
                let right = right.iter().filter(|c| self.beside_it(**c).is_some());
                let right = right.count() as f32 * BESIDE;
                let middle = size.width / 2.0;
                let (across, below) = match size.height {
                    high if high < TIME_ABOVE => (size.width - 52.0 - right, high),
                    high if high < SLIM => (middle, high),
                    // The time is in the bar above the window.
                    _ if self.around.one_bar => (middle, 0.0),
                    _ => (middle, BELOW_THE_TIME),
                };
                let [across, below] = [across, below].map(|at| (at * look::size()).round());
                let own = self.shows_alone().and_then(|corner| self.middle_of(corner));
                let (small, across) = match own {
                    Some(own) => (" small", (own * look::size()).round()),
                    None => ("", across),
                };
                format!("TalkOS menu{small} {across} {below}")
            }
            false => "TalkOS".to_string(),
        }
    }

    fn theme(&self, _: window::Id) -> Theme {
        Theme::custom(
            "TalkOS",
            iced::theme::Palette {
                background: look::paper(),
                text: look::ink(),
                primary: look::accent(),
                success: look::accent(),
                warning: look::cloud(),
                danger: look::danger(),
            },
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        let events = iced::event::listen_with(|event, status, id| {
            let told = match event {
                Event::Window(window::Event::Resized(size)) => Message::Resized(size),
                Event::Window(window::Event::Focused) => Message::Focused(true),
                Event::Window(window::Event::Unfocused) => Message::Focused(false),
                Event::Window(window::Event::Closed) => Message::Gone,
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => Message::Pressed,
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Message::Released
                }
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                    let at = POINTER.lock().map(|at| *at).unwrap_or_default();
                    Message::Menu(at)
                }
                other => return typed_or_moved(other, status),
            };
            Some(Message::From(id, Box::new(told)))
        });
        let time = Subscription::run(minutes);
        let again = match self.settings.is_some() {
            true => Subscription::run(now_and_then),
            false => Subscription::none(),
        };
        let swells = match self.swell() > 0.0 {
            true => Subscription::run(many_moments),
            false => Subscription::none(),
        };
        Subscription::batch([events, time, again, swells])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        // The look may be another one by now. This only asks for the date of
        // its file.
        let was = look::size();
        let before = self.size.now();
        let dress = match look::read() {
            true => dress_the_bar(),
            false => Task::none(),
        };
        let secure = self.is_secure();
        let only_seen = matches!(message, Message::Seen(_));
        self.turned ^= matches!(
            message,
            Message::Answered(_)
                | Message::Send
                | Message::Say(_)
                | Message::RunAgain(_)
                | Message::Aside(..)
                | Message::ShowAll(_)
                | Message::Sources(_)
                | Message::Read(_)
        );
        let next = self.take(message);
        let same = self.same_in_the_box(secure);
        let next = Task::batch([next, same, dress, self.is_told(only_seen)]);
        if (look::size() - was).abs() < 0.01 {
            return next;
        }
        let slim = before
            .filter(|size| size.height < SLIM)
            .map(|size| size.height);
        if slim.is_some() {
            self.slim_was = slim;
        }
        self.resized += 1;
        let resized = self.resized;
        let settle = in_background(move |send| {
            std::thread::sleep(Duration::from_millis(250));
            send(Message::SettleSize(resized));
        });
        Task::batch([next, settle])
    }

    fn take(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Connected(Ok((client, welcome))) => {
                no_crash_report(welcome.status.private);
                self.client = Some(client);
                self.finding = false;
                if !self.busy {
                    self.waiting.store(false, Ordering::Relaxed);
                }
                self.no_more_questions();
                self.greeting = welcome.greeting.clone();
                self.unseen = welcome.news;
                let more = match welcome.more {
                    true => in_background(|send| {
                        if let Some((says, then)) = Client::by_the_way(&paths::socket_path()) {
                            send(Message::ByTheWay(says, then));
                        }
                    }),
                    false => Task::none(),
                };
                self.suggestions = welcome.suggestions.clone();
                self.now.timers = welcome.status.timers.clone();
                self.status = welcome.status.clone();
                keep_clock(self.status.counts_to_24);
                self.show_talk(&welcome.so_far);
                // Once nobody waits for anything, so that the menu opens at
                // once the first time too.
                let reads = in_background(|send| {
                    std::thread::sleep(MENU_AHEAD);
                    send(Message::LookAgain);
                });
                let reads = Task::batch([reads, self.look_at_the_past()]);
                if self.landed.is_some() {
                    return Task::batch([self.show_newest(), self.take_what_landed(), reads]);
                }
                let first = match self.early.take() {
                    Some(words) => self.say(words),
                    None if std::mem::take(&mut self.settings_first) => {
                        Task::batch([self.show_newest(), self.read_the_settings()])
                    }
                    None => Task::batch([self.show_newest(), self.show_the_news()]),
                };
                Task::batch([first, reads, more])
            }
            Message::Connected(Err(e)) => {
                self.finding = false;
                self.reply = Some(Reply::sorry(t!("window.i_cant_start", e = e)));
                Task::none()
            }
            Message::CutOff { again, heard } => self.is_cut_off(again, heard),
            Message::FoundAgain(Ok((client, welcome))) => {
                self.finding = false;
                self.client = Some(client);
                let was_private = self.status.private;
                self.now.timers = welcome.status.timers.clone();
                self.status = welcome.status.clone();
                no_crash_report(self.status.private);
                keep_clock(self.status.counts_to_24);
                if was_private && !self.status.private {
                    // It was meant for a chat that is gone. It stays in the
                    // line, and Enter is theirs.
                    self.back_in_the_line();
                    self.said.clear();
                    self.say_apart(Reply::sorry(format!("{PrivateOver}.")));
                    return self.show_newest();
                }
                match self.early.take() {
                    Some(words) => self.say(words),
                    None => self.take_what_landed(),
                }
            }
            Message::FoundAgain(Err(Gone::Updated)) => {
                self.finding = false;
                let words = self.early.take();
                self.take(Message::Outdated(words))
            }
            Message::FoundAgain(Err(Gone::Lost)) => {
                self.finding = false;
                self.back_in_the_line();
                self.say_apart(Reply::sorry(t!("window.i_cant_find_the_rest")));
                self.show_newest()
            }
            Message::Opened => Task::none(),
            Message::Heard(aloud::Wants::Hear(listens)) => {
                self.voice.is_heard(listens);
                Task::none()
            }
            Message::Heard(aloud::Wants::Press(number)) => match self.voice.pressed(number) {
                Some(message) => self.take(message),
                None => Task::none(),
            },
            Message::Heard(aloud::Wants::Write(words)) => self.take(Message::Typed(words)),
            Message::Seen(pieces) => {
                self.looks = false;
                self.voice.shows(&pieces);
                Task::none()
            }
            Message::From(id, told) if self.menu_window == Some(id) => match *told {
                // Whoever hears the window hears the one that has the keys.
                Message::Focused(is) if self.voice.is_new_there(is) => {
                    self.take(Message::From(id, told))
                }
                Message::Gone => {
                    self.menu_closed = self.closed_now();
                    self.close_the_settings()
                }
                Message::Focused(true) => {
                    self.left = self.left.wrapping_add(1);
                    Task::none()
                }
                // The box to choose a folder in is open, and belongs in front.
                Message::Focused(false) if self.is_choosing() => {
                    self.left = self.left.wrapping_add(1);
                    Task::none()
                }
                // What was picked here moved a window, and that took the keys.
                Message::Focused(false) if self.menu_has_to_stay() => {
                    self.left = self.left.wrapping_add(1);
                    let now = self.left;
                    in_background(move |send| {
                        std::thread::sleep(Duration::from_millis(400));
                        send(Message::StillAway(now));
                    })
                }
                told @ Message::Released => self.update(told),
                // Pressed anywhere else.
                Message::Focused(false) => {
                    self.menu_closed = self.closed_now();
                    self.close_the_settings()
                }
                _ => Task::none(),
            },
            Message::From(id, told) if self.window == Some(id) => match *told {
                Message::Gone => iced::exit(),
                told => self.update(told),
            },
            // One that is closed already.
            Message::From(..) | Message::Gone => Task::none(),
            Message::Tick(now) => {
                self.ticks += 1;
                let question = now.question.clone();
                self.now = *now;
                let asks = self.ask(question);
                self.the_job_goes_on();
                asks
            }
            Message::Focused(is) => {
                // Nobody says so when Ctrl goes up over another window.
                self.ctrl &= is;
                CTRL.fetch_and(is, Ordering::Relaxed);
                // However they got here, the cursor waits in the line.
                let to_the_line = match !self.focused && self.settings.is_none() {
                    true => operation::focus(INPUT),
                    false => Task::none(),
                };
                self.focused = is;
                self.voice.has_the_keys(is);
                match is {
                    // The desktops may have moved, or have other names now.
                    true => {
                        Task::batch([to_the_line, ask_for_the_side(), self.ask_whether_it_fills()])
                    }
                    // The menu took the keys, and gives them back.
                    false if self.menu_window.is_some() => Task::none(),
                    false => self.slim_again(),
                }
            }
            Message::Desktop(is) => {
                look::goes_with(is);
                Task::none()
            }
            Message::Placed(side) => {
                self.side = side;
                self.show_the_news()
            }
            Message::Answer(words) => self.answer(words),
            Message::OnTimer(id, what) => {
                let here = chrono::Local::now();
                if let Some(timer) = self.now.timers.iter_mut().find(|t| t.id == id) {
                    match what {
                        OnTimer::Pause => timer.pause(here),
                        OnTimer::GoOn => timer.go_on(here),
                        OnTimer::More => timer.add(chrono::Duration::minutes(1), here),
                        OnTimer::Stop => self.now.timers.retain(|t| t.id != id),
                    }
                }
                std::thread::spawn(move || Client::on_timer(&paths::socket_path(), id, what));
                Task::none()
            }
            Message::OnPlayer(what) => {
                // It shows at once, and what the player says of it follows.
                if let Some(on) = &mut self.now.on_air {
                    match what {
                        OnPlayer::Pause => on.plays = false,
                        OnPlayer::GoOn => on.plays = true,
                        OnPlayer::Mute => on.muted = true,
                        OnPlayer::Unmute => on.muted = false,
                        OnPlayer::Next => {}
                        OnPlayer::Quit => self.now.on_air = None,
                    }
                }
                std::thread::spawn(move || Client::on_player(&paths::socket_path(), what));
                Task::none()
            }
            Message::FromDrawn(news) => {
                if let (Some(drawn), drawn::News::Ended(code)) = (&mut self.drawn, news) {
                    drawn.ended = Some(code);
                    let record = drawn.as_a_command(code);
                    std::thread::spawn(|| Client::had_the_window(&paths::socket_path(), record));
                    // Why it couldn't begin is read before it goes.
                    if code == Some(0) {
                        return self.close_drawn();
                    }
                }
                Task::none()
            }
            Message::DrawnKey(key, text, held) => {
                let Some(drawn) = &self.drawn else {
                    return Task::none();
                };
                let own = held.control() && held.shift();
                match &key {
                    _ if drawn.ended.is_some() => return self.close_drawn(),
                    keyboard::Key::Character(c) if own && c.eq_ignore_ascii_case("v") => {
                        return clipboard::read().map(Message::DrawnPaste);
                    }
                    keyboard::Key::Character(c) if own && c.eq_ignore_ascii_case("c") => {
                        return to_the_clipboard(drawn.words());
                    }
                    _ => {}
                }
                if let Some(bytes) = drawn.key(&key, text.as_deref(), held) {
                    drawn.types(&bytes);
                }
                Task::none()
            }
            Message::DrawnPaste(text) => {
                if let (Some(drawn), Some(text)) = (&self.drawn, text) {
                    drawn.pastes(&text);
                }
                Task::none()
            }
            Message::DrawnWheel(up) => {
                if let Some(drawn) = &self.drawn {
                    drawn.scrolls(up);
                }
                Task::none()
            }
            Message::DrawnFits(wide, high) => {
                if let Some(drawn) = &self.drawn {
                    drawn.fits(wide, high);
                }
                Task::none()
            }
            Message::CloseDrawn => self.close_drawn(),
            Message::LockNow => {
                self.now.open_for = None;
                std::thread::spawn(|| Client::lock_now(&paths::socket_path()));
                Task::none()
            }
            Message::Drag => match self.held.take() {
                Some(_) => self.window.map_or_else(Task::none, window::drag),
                None => Task::none(),
            },
            Message::Hold(held) => {
                self.held = held.then_some(None);
                Task::none()
            }
            Message::Moves(to) => match self.held {
                Some(Some(from)) if from.distance(to) >= A_MOVE => self.update(Message::Drag),
                Some(None) => {
                    self.held = Some(Some(to));
                    Task::none()
                }
                _ => Task::none(),
            },
            Message::Fill(how) => {
                let how = match (how, self.fills) {
                    ("full", true) => "as-it-was",
                    _ => how,
                };
                let Some(id) = self.window else {
                    return Task::none();
                };
                // Without the add-on any desktop can still do it.
                if !windows::extension_runs() {
                    let now = match self.fills {
                        true => window::Mode::Windowed,
                        false => window::Mode::Fullscreen,
                    };
                    return window::set_mode(id, now);
                }
                in_background(move |_| place(how))
            }
            Message::ToASide(right) => in_background(move |_| {
                place(if right { "to-the-right" } else { "to-the-left" });
            }),
            Message::Fills(fills, around) => {
                (self.fills, self.around) = (fills, around);
                match self.asks_the_size.take() {
                    Some(true) => self.ask_whether_it_fills(),
                    _ => Task::none(),
                }
            }
            Message::Pull(direction) => match self.window {
                Some(id) => window::drag_resize(id, direction),
                None => Task::none(),
            },
            Message::Resized(size) => {
                self.size.keep(size);
                self.ask_whether_it_fills()
            }
            Message::Edit(action) => {
                let edits = action.is_edit();
                self.editor.perform(action);
                match edits {
                    true => {
                        let typed = self.editor.text();
                        self.take(Message::Typed(typed))
                    }
                    false => Task::none(),
                }
            }
            Message::Unfold => {
                self.unfolded = !self.unfolded;
                operation::focus(INPUT)
            }
            // Ctrl and + also type a +, and that isn't meant for the line.
            Message::Typed(typed) if self.is_a_size_key(&typed) => Task::none(),
            // It belongs to the command that waits, and to nothing else.
            Message::Typed(typed) if self.question.is_some() || self.after_a_secret => {
                match self.choice_of(&typed) {
                    Some(answer) => self.answer(answer),
                    None => {
                        keys::wipe(&mut self.input);
                        self.input = typed;
                        Task::none()
                    }
                }
            }
            // What goes into the hidden box is matched with nothing.
            Message::Typed(typed) if self.is_secret(&typed) => {
                if let Some(answer) = self.button_of(&typed) {
                    return self.say(answer);
                }
                keys::wipe(&mut self.input);
                self.input = typed;
                self.matches = Matches::default();
                Task::none()
            }
            Message::Typed(typed) => {
                if let Some(answer) = self.button_of(&typed) {
                    return self.say(answer);
                }
                self.selection.borrow_mut().clear();
                self.input = typed;
                // What changed since isn't what they sent.
                self.early = None;
                self.back = 0;
                self.match_input();
                // A line has no room for a second one.
                match self.is_tall() {
                    true => self.open_for_an_answer(),
                    false => Task::none(),
                }
            }
            Message::Matched(matches) => {
                // An answer to what has been typed over since is no use.
                if matches.typed == self.input {
                    self.picked = (matches.sure || self.searches).then_some(0);
                    self.matches = matches;
                }
                Task::none()
            }
            Message::SearchBack => {
                if self.question.is_some() || self.after_a_secret || self.is_tall() {
                    return Task::none();
                }
                match self.searches {
                    true => self.step_in_matches(true),
                    false => {
                        self.searches = true;
                        self.matches = Matches::default();
                        self.match_input();
                    }
                }
                Task::none()
            }
            Message::TakeInTheLine(command) => self.take_in_the_line(command),
            Message::Send if self.searches => {
                let Some(found) = self.picked.and_then(|i| self.shown_matches().get(i)) else {
                    return Task::none();
                };
                let command = found.say.clone();
                self.stop_searching();
                self.say_or_run(command, How::Again)
            }
            Message::Send if self.question.is_some() => {
                if self.is_too_soon() {
                    return Task::none();
                }
                let words = std::mem::take(&mut self.input);
                self.answer(words)
            }
            Message::Send if self.after_a_secret => Task::none(),
            Message::Send if self.is_secret(&self.input) => self.say_hidden(),
            Message::Send => {
                let picked = self.picked.and_then(|i| self.shown_matches().get(i));
                let words = match picked {
                    Some(found) => found.say.clone(),
                    None => self.input.trim().to_string(),
                };
                let words = match self.block.take() {
                    Some(block) if words.is_empty() => block,
                    Some(block) => format!("{words}\n{block}"),
                    None => words,
                };
                match self.with_it.is_empty() {
                    true => self.say(words),
                    false => self.say_with_pictures(words),
                }
            }
            Message::TakeOff(path) => {
                self.with_it.retain(|one| one.path != path);
                operation::focus(INPUT)
            }
            Message::Say(words) => self.say(words),
            Message::RunAgain(words) => self.say_or_run(words, How::Again),
            Message::Progress(Progress::Doing(what)) => {
                self.doing = Some(what);
                Task::none()
            }
            Message::Progress(Progress::Text(piece)) => {
                self.doing = None;
                self.streaming.push_str(&piece);
                from_where::take_out_numbers(&mut self.streaming);
                Task::none()
            }
            Message::Answered(answer) => {
                self.busy = false;
                self.not_yet = None;
                self.no_more_questions();
                self.now.job = None;
                self.waiting.store(false, Ordering::Relaxed);
                self.doing = None;
                let mut reply = match answer {
                    Ok((reply, status)) => {
                        // Another conversation starts with an empty window.
                        if status.conversation != self.status.conversation {
                            self.past.clear();
                        }
                        if status.private != self.status.private {
                            self.said.clear();
                            no_crash_report(status.private);
                        }
                        self.now.timers = status.timers.clone();
                        self.status = status;
                        keep_clock(self.status.counts_to_24);
                        let mut reply = *reply;
                        if let (Some(took), Some(last)) = (reply.took.take(), self.past.last_mut())
                        {
                            last.picked = last.offered.contains(&took).then_some(took);
                        }
                        if let Some(talk) = reply.talk.take() {
                            self.show_talk(&talk);
                        }
                        reply
                    }
                    Err(e) => Reply::sorry(e),
                };
                let begins = reply.screen.take().map_or_else(Task::none, |what| {
                    match drawn::Drawn::start(&what) {
                        Ok((drawn, told)) => {
                            self.drawn = Some(drawn);
                            DRAWN.store(true, Ordering::Relaxed);
                            Task::run(told, Message::FromDrawn)
                        }
                        Err(e) => {
                            reply = Reply::sorry(e.to_string());
                            Task::none()
                        }
                    }
                });
                let aside = reply.step_aside && reply.ok && !reply.asks;
                // One that belongs to a side of the screen stays there, and
                // lets what was opened come in front of it.
                if aside && self.side.is_none() {
                    return iced::exit();
                }
                let open = match aside {
                    true => Task::none(),
                    false => self.open_for_an_answer(),
                };
                let open = match self.around.has_his_own {
                    true => Task::batch([open, self.ask_whether_it_fills()]),
                    false => open,
                };
                let copy = reply.copy.take().map_or_else(Task::none, to_the_clipboard);
                let menu = reply.menu.take();
                self.keep_the_asides();
                // A question is for them to answer first, and what waited goes
                // back into the line.
                let then = self.then.take();
                let goes = !reply.asks && reply.secret.is_none() && menu.is_none();
                let next = match then {
                    Some(words) if goes => Task::done(Message::Say(words)),
                    Some(words) => {
                        self.input = words;
                        Task::none()
                    }
                    None => Task::none(),
                };
                // Opened while he worked: how things are now, and what was
                // pressed there.
                let pressed = self.picked_next.take().filter(|_| goes);
                let there = match (&self.settings, pressed) {
                    (Some(open), Some((say, shows))) if !open.asks() => self.pick(say, shows),
                    (Some(_), _) => Task::done(Message::LookAgain),
                    (None, _) => Task::none(),
                };
                let look = Task::batch([
                    self.look_at_pictures(&reply.pictures),
                    self.look_at_the_past(),
                    there,
                ]);
                self.reply = Some(put_behind(reply));
                self.news = self.away > NEAR;
                let landed = self.take_what_landed();
                if !self.busy {
                    let reply = self.reply.as_ref();
                    let asks = reply.is_some_and(|reply| reply.asks || reply.secret.is_some());
                    the_taco_says(if asks { "asks" } else { "done" });
                }
                // The menu was asked for, or a part of it.
                if let Some(tab) = menu.filter(|_| self.settings.is_none()) {
                    if [HELP, ABOUT].contains(&tab.as_str()) {
                        return Task::batch([open, landed, self.open_the_help(&tab)]);
                    }
                    if !tab.is_empty() {
                        self.last_tab = tab;
                    }
                    return Task::batch([open, landed, self.read_the_settings()]);
                }
                Task::batch([
                    operation::focus(INPUT),
                    copy,
                    open,
                    ask_for_the_side(),
                    landed,
                    next,
                    look,
                    begins,
                ])
            }
            Message::Picture(path, small) => {
                self.pictures.insert(path, small);
                Task::none()
            }
            Message::ByTheWay(says, then) => {
                if self.busy || self.reply.is_some() {
                    return Task::none();
                }
                self.greeting = [self.greeting.trim_end(), &says].join("\n\n");
                self.suggestions = then;
                self.unseen = true;
                self.show_the_news()
            }
            // One of his own pages, which needs nobody who thinks.
            Message::Aside(_, Some(reply)) if reply.menu.is_some() => {
                if let Some(tab) = reply.menu.filter(|tab| !tab.is_empty()) {
                    self.last_tab = tab;
                }
                self.read_the_settings()
            }
            Message::Aside(words, Some(reply)) => {
                self.asides.push((words, *reply));
                Task::none()
            }
            // It was over in the meantime.
            Message::Aside(words, None) if !self.busy => self.say(words),
            Message::Aside(words, None) => {
                // One waits, and a second one takes its place.
                self.then = Some(words);
                Task::none()
            }
            Message::Outdated(words) => {
                self.busy = false;
                self.no_more_questions();
                self.waiting.store(false, Ordering::Relaxed);
                self.doing = None;
                let said = words.is_some();
                // Comes back only when that didn't work.
                open_again(words);
                self.say_apart(Reply::sorry(match said {
                    true => t!("window.i_was_just_updated_close_me"),
                    false => {
                        t!("window.i_was_just_updated_close_me_2")
                    }
                }));
                Task::none()
            }
            Message::Pressed => {
                let mut selection = self.selection.borrow_mut();
                let on_words = std::mem::take(&mut selection.pressed);
                if !on_words && self.menu.is_none() {
                    selection.clear();
                }
                Task::none()
            }
            // Let go beside the slider, or beside the window.
            Message::Released
                if self
                    .settings
                    .as_ref()
                    .is_some_and(|open| open.held.is_some()) =>
            {
                self.update(Message::SlideDone)
            }
            Message::Released => {
                // What is selected can be pasted with the middle button, as
                // everywhere on Linux.
                match self.selected() {
                    Some(text) => clipboard::write_primary(text),
                    None => Task::none(),
                }
            }
            Message::Menu(at) => {
                // A right click on an icon asks where that icon goes.
                self.menu = self.shows_alone().is_none().then_some(at);
                Task::none()
            }
            Message::CopySelected => {
                self.menu = None;
                self.selected().map_or_else(Task::none, to_the_clipboard)
            }
            Message::Copy(piece) => {
                self.menu = None;
                let Some(text) = self.text_of(piece) else {
                    return Task::none();
                };
                self.copied = Some(piece);
                Task::batch([
                    to_the_clipboard(text),
                    in_background(|send| {
                        std::thread::sleep(Duration::from_millis(1600));
                        send(Message::CopiedIsOld);
                    }),
                ])
            }
            Message::ShowAll(_) if self.settings.is_some() => {
                if let Some(open) = &mut self.settings {
                    open.shows_all = !open.shows_all;
                }
                self.show_the_menu()
            }
            Message::ShowAll(place) => {
                self.selection.borrow_mut().clear();
                self.all_shown = (self.all_shown != Some(place)).then_some(place);
                Task::none()
            }
            Message::Sources(place) => {
                self.sources_shown = (self.sources_shown != Some(place)).then_some(place);
                Task::none()
            }
            Message::Read(step) => self.read.take(step),
            Message::CopiedIsOld => {
                self.copied = None;
                Task::none()
            }
            Message::SelectAll => {
                self.menu = None;
                let ends = {
                    let pieces = self.pieces();
                    pieces.first().zip(pieces.last()).map(|(a, b)| (a.0, b.0))
                };
                if let Some((first, last)) = ends {
                    self.selection.borrow_mut().select_all(first, last);
                }
                Task::none()
            }
            Message::Paste => {
                self.menu = None;
                clipboard::read().map(|clip| Message::Clip(clip, None))
            }
            Message::AskedElsewhere(asked) => {
                self.to_do.push_back(asked);
                the_taco_says("works");
                self.take_what_landed()
            }
            Message::FromTheTaco(None, then) => {
                self.not_yet = Some(match then {
                    Then::IsAPicture => t!("window.a_picture_is_copied"),
                    _ => t!("window.nothing_is_copied"),
                });
                operation::focus(INPUT)
            }
            Message::FromTheTaco(text, then) => {
                let empty = self.input.trim().is_empty() && self.block.is_none();
                // Nobody's answer or password, and not together with what was
                // typed before.
                let free = self.question.is_none() && !self.after_a_secret && !self.is_secure();
                let goes = then == Then::Go && empty && free && !self.busy;
                self.not_yet = (then == Then::Go && !goes).then_some(t!("window.pasted_not_run"));
                let put = self.take(Message::Clip(text, None));
                match goes {
                    true => Task::batch([put, self.take(Message::Send)]),
                    false => put,
                }
            }
            Message::PastedInto(line) => {
                clipboard::read().map(move |clip| Message::Clip(clip, Some(line.clone())))
            }
            // A picture, or nothing at all. The desktop has the picture and
            // gives it back as a file that was dropped here.
            Message::Clip(clip, _) if clip.as_ref().is_none_or(String::is_empty) => {
                if self.question.is_some() || self.after_a_secret || self.is_secure() {
                    self.not_yet = Some(t!("window.no_text_to_paste"));
                    return operation::focus(INPUT);
                }
                in_background(|say| say(Message::PictureComes(is_placed("picture"))))
            }
            Message::PictureComes(comes) => {
                self.not_yet = (!comes).then_some(t!("window.no_text_to_paste"));
                operation::focus(INPUT)
            }
            Message::Clip(clip, line) => {
                let clip = clip.unwrap_or_default();
                let clip = clip.trim_matches(['\n', '\r']);
                if self.question.is_some() || self.after_a_secret {
                    let clip = clip.lines().next().unwrap_or_default();
                    self.input = line.unwrap_or_else(|| format!("{}{clip}", self.input));
                    return operation::focus(INPUT).chain(operation::move_cursor_to_end(INPUT));
                }
                // Several lines never go in as one, and never run by themselves.
                let clip = clip.replace('\r', "");
                let talk = self.hidden().is_none() && !keys::is_a_key(&clip) && !self.is_secure();
                let long = clip.lines().count() > MANY_LINES || clip.len() > MANY_LETTERS;
                if talk && long {
                    self.unfolded = clip.lines().count() <= OPEN_LINES;
                    self.block_runs = bash_or_talk::is_bash(&clip);
                    self.block = Some(clip);
                    let open = self.open_for_an_answer();
                    return Task::batch([open, operation::focus(INPUT)]);
                }
                if talk && line.is_none() {
                    let plain = clip.replace('\t', "    ");
                    let paste = text_editor::Edit::Paste(Arc::new(plain));
                    let edit = Message::Edit(text_editor::Action::Edit(paste));
                    return Task::batch([self.take(edit), operation::focus(INPUT)]);
                } else {
                    let line = line.unwrap_or_else(|| {
                        let plain: String = clip.chars().filter(|c| !c.is_control()).collect();
                        format!("{}{plain}", self.input)
                    });
                    // A key has no spaces, whatever came along with it.
                    self.input = match self.hidden().is_some() || keys::is_a_key(&line) {
                        true => line.split_whitespace().collect(),
                        false => line,
                    };
                    self.back = 0;
                    if keys::is_a_key(&self.input) {
                        self.matches = Matches::default();
                    } else {
                        self.match_input();
                    }
                }
                operation::focus(INPUT).chain(operation::move_cursor_to_end(INPUT))
            }
            Message::DropBlock => {
                self.block = None;
                operation::focus(INPUT)
            }
            Message::Scrolled(view) => self.scrolled(&view),
            Message::ToNewest => self.show_newest(),
            Message::UsualLook if look::is_hard_to_read() => {
                look::as_made();
                Task::none()
            }
            Message::UsualLook => self.zoom(1.0),
            Message::Zoom(bigger) => self.zoom(next_size(look::own_size(), bigger)),
            Message::Ctrl(held) => {
                self.ctrl = held;
                Task::none()
            }
            Message::Wheel(turned) => {
                let notches = match turned {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / 60.0,
                };
                match self.notches.turn(notches, Instant::now()) {
                    0 => Task::none(),
                    steps => self.zoom(next_size(look::own_size(), steps > 0)),
                }
            }
            Message::SettleSize(which) if which == self.resized => self.settle_the_size(),
            Message::SettleSize(_) => Task::none(),
            Message::ZoomSeen => {
                if self.zoomed.is_some_and(|at| at.elapsed() >= SIZE_SHOWN) {
                    self.zoomed = None;
                }
                Task::none()
            }
            Message::Older => Task::none(),
            Message::Earlier => {
                self.shown += SHOWN;
                self.look_at_the_past()
            }
            Message::AllAsked(place) => {
                self.all_asked = (self.all_asked != Some(place)).then_some(place);
                Task::none()
            }
            Message::NoMenu => {
                self.menu = None;
                Task::none()
            }
            // Nothing listens here yet, and it never looks as if.
            Message::Mic if self.busy => Task::none(),
            Message::Mic => {
                self.make_room_for(String::new());
                self.reply = Some(
                    Reply::say(t!("window.talking_isnt_set_up"))
                        .choice(t!("window.hide_the_button"), "hide the mic button"),
                );
                let open = self.open_for_an_answer();
                Task::batch([operation::focus(INPUT), self.show_newest(), open])
            }
            Message::Over(files) => {
                self.over = files;
                Task::none()
            }
            Message::Here(files) => {
                self.over = None;
                self.landed = Some(files);
                self.take_what_landed()
            }
            // One picture's menu makes room for all of it.
            Message::Settings if self.shows_alone().is_some() => {
                Task::batch([self.hide_the_menu(), self.read_the_settings()])
            }
            Message::Settings if self.settings.is_some() => self.close_the_settings(),
            Message::Settings if self.was_just_closed(None) => {
                self.menu_closed = None;
                Task::none()
            }
            Message::OnlySettings if self.settings.is_some() && self.shows_alone().is_none() => {
                Task::none()
            }
            Message::OnlySettings if self.was_just_closed(None) => Task::none(),
            Message::Settings | Message::OnlySettings => self.read_the_settings(),
            // It is open with what was known before.
            Message::SettingsAre(Ok(menu))
                if self.settings.is_some() && self.shows_alone().is_none() =>
            {
                self.menu_comes = false;
                self.update(Message::StillAre(menu))
            }
            Message::SettingsAre(Ok(menu)) => {
                self.menu_comes = false;
                self.keep_the_menu(&menu);
                if let Some(part) = self.helps_with.take() {
                    self.settings = Some(menu::Open::help(menu, part));
                    return Task::batch([operation::focus(NOWHERE), self.show_the_menu()]);
                }
                self.settings = Some(menu::Open::new(menu, &self.last_tab));
                // The arrows are for the menu now, and not for the line.
                Task::batch([operation::focus(NOWHERE), self.show_the_menu()])
            }
            Message::SettingsAre(Err(e)) => {
                self.menu_comes = false;
                self.say_apart(Reply::sorry(e));
                Task::none()
            }
            Message::LookAgain => {
                let Some(client) = self.client.clone().filter(|_| !self.busy) else {
                    return Task::none();
                };
                in_background(move |send| {
                    // Whoever has the line to the service goes first.
                    let since = Instant::now();
                    let menu = client.0.try_lock().ok().and_then(|mut c| c.menu().ok());
                    if let Some(menu) = menu {
                        let took = u64::try_from(since.elapsed().as_millis());
                        LOOK_TOOK.store(took.unwrap_or(u64::MAX), Ordering::Relaxed);
                        send(Message::StillAre(menu));
                    }
                })
            }
            Message::StillAre(menu) => {
                self.keep_the_menu(&menu);
                if let Some(open) = self.settings.as_mut().filter(|open| open.held.is_none()) {
                    if !self.busy {
                        open.take(menu);
                    }
                }
                Task::none()
            }
            Message::Still(still) => {
                self.still = still;
                Task::none()
            }
            Message::Swell => Task::none(),
            Message::StillAway(at) if at != self.left || self.settings.is_none() => Task::none(),
            // The extension gives them back.
            Message::StillAway(_) => in_background(|_| place("menu")),
            Message::Pick(say) => {
                if let Some(open) = self.settings.as_mut().filter(|_| !self.busy) {
                    open.it_went();
                }
                self.pick(say, false)
            }
            Message::Show(say) => self.pick(say, true),
            Message::Page(name) => {
                if let Some(open) = &mut self.settings {
                    open.to(&name);
                }
                Task::none()
            }
            Message::Back => {
                let does = self.settings.as_mut().map(menu::Open::back);
                self.does(does.unwrap_or(menu::Does::Nothing))
            }
            Message::CloseSettings => self.close_the_settings(),
            Message::Chosen(say, in_the_menu) => {
                self.menu_stays = Some(Instant::now());
                let Some(say) = say else {
                    return Task::none();
                };
                match in_the_menu {
                    true => self.pick(say, false),
                    false => self.say(say),
                }
            }
            Message::Picked(Ok((reply, status, menu))) => {
                self.busy = false;
                self.picks = false;
                self.not_yet = None;
                self.waiting.store(false, Ordering::Relaxed);
                no_crash_report(status.private);
                self.now.timers = status.timers.clone();
                self.status = status;
                keep_clock(self.status.counts_to_24);
                self.menu_stays = Some(Instant::now());
                let there = std::mem::take(&mut self.asked_there);
                // More than a few words gets the page, with a way back.
                let long = reply.details.is_some() || !reply.choices.is_empty();
                let shows = std::mem::take(&mut self.shows) || there && long;
                let next = self.picked_next.take();
                self.no_more_questions();
                // The settings of the computer opened, or the screen is locked.
                if reply.step_aside {
                    return self.hide_the_menu();
                }
                let types = reply.secret.is_some();
                if self.settings.is_none() && !types && (reply.asks || !reply.ok) {
                    self.say_apart(*reply);
                    return Task::none();
                }
                if let Some(open) = &mut self.settings {
                    open.take(menu);
                    open.answered();
                    let more = reply.details.is_some() || !reply.choices.is_empty() || !reply.ok;
                    // After a question, what came of it is a line below.
                    if reply.asks || types || shows && (more || open.page.is_none()) {
                        open.read(*reply);
                    } else if !open.goes_on() && reply.ok {
                        // Done, and seen where it was pressed.
                        return self.close_the_settings();
                    } else {
                        open.page = None;
                        if open.alone.is_none() {
                            open.at = menu::At::Tabs;
                        }
                        open.says = Some(reply.text);
                    }
                }
                if types {
                    keys::wipe(&mut self.input);
                    return Task::batch([self.show_the_menu(), operation::focus(MENU_LINE)]);
                }
                // The letters may have another size now.
                let shown = Task::batch([self.show_the_menu(), ask_for_the_side()]);
                // Never as an answer to a question that came up meanwhile.
                match next.filter(|_| self.settings.as_ref().is_some_and(|open| !open.asks())) {
                    Some((say, shows)) => Task::batch([shown, self.pick(say, shows)]),
                    None => shown,
                }
            }
            Message::Picked(Err(e)) => {
                self.busy = false;
                self.picks = false;
                self.waiting.store(false, Ordering::Relaxed);
                self.client = None;
                let find = self.find_him();
                // What was pressed before it failed was about something else.
                self.picked_next = None;
                self.shows = false;
                self.no_more_questions();
                self.say_apart(Reply::sorry(e));
                Task::batch([self.hide_the_menu(), find])
            }
            Message::TypedThere(text) => {
                if let Some(open) = &mut self.settings {
                    open.typed_there(text);
                }
                Task::none()
            }
            Message::AskThere => self.ask_there(),
            Message::Write(say) => {
                self.input = say;
                Task::batch([
                    self.hide_the_menu(),
                    operation::focus(INPUT).chain(operation::move_cursor_to_end(INPUT)),
                ])
            }
            Message::FromMenu(say) => self.does(menu::Does::Leave(say)),
            Message::OlderChats => {
                if let Some(open) = &mut self.settings {
                    open.shows_older();
                }
                Task::none()
            }
            Message::Calendar => {
                let hide = self.hide_the_menu();
                // The desktop does it at once, he only when it can't.
                if windows::extension_runs() {
                    return Task::batch([hide, in_background(|_| place("calendar"))]);
                }
                let say = "show the calendar under the time".to_string();
                Task::batch([hide, self.pick(say, false)])
            }
            Message::TickBox(word) => {
                if let Some(open) = &mut self.settings {
                    open.tick(&word);
                }
                Task::none()
            }
            Message::Tab(tab) => {
                let Some(open) = &mut self.settings else {
                    return Task::none();
                };
                if let Some(say) = open.leads(tab).map(str::to_string) {
                    return self.does(menu::Does::Leave(say));
                }
                open.show(tab);
                self.last_tab = open.name().to_string();
                Task::none()
            }
            Message::Beside(corner, false) if self.shows_alone() == Some(corner) => {
                self.close_the_settings()
            }
            // The press that closes it took the keys and closed it already.
            Message::Beside(corner, false) if self.was_just_closed(Some(corner)) => {
                self.menu_closed = None;
                Task::none()
            }
            Message::Beside(corner, places) => {
                let hide = self.hide_the_menu();
                let is = |icon: &&Icon| icon.picture.corner() == corner;
                let Some(icon) = self.now.beside.iter().find(is).cloned() else {
                    return hide;
                };
                self.menu = None;
                // Nothing to choose from: it does the one thing it's for.
                if let Some(say) = icon.press.clone().filter(|_| !places) {
                    return Task::batch([hide, self.pick(say, false)]);
                }
                self.settings = Some(menu::Open::alone(icon, places));
                // The keyboard or Ubuntu's own menu may have changed it since.
                let now = self.update(Message::LookAgain);
                Task::batch([hide, operation::focus(NOWHERE), self.show_the_menu(), now])
            }
            Message::Where(icon) => {
                if let Some(open) = &mut self.settings {
                    open.ask_where(icon);
                }
                Task::none()
            }
            Message::Icon(icon) => {
                let does = self.settings.as_mut().map(|open| open.press(icon));
                self.does(does.unwrap_or(menu::Does::Nothing))
            }
            Message::Up => {
                self.settings.as_mut().map(menu::Open::up);
                Task::none()
            }
            Message::Louder(lines) => {
                let Some(open) = self.settings.as_mut().filter(|_| !self.busy) else {
                    return Task::none();
                };
                if !open.scroll_the_volume(lines) {
                    return Task::none();
                }
                self.scrolled_at = self.scrolled_at.wrapping_add(1);
                let now = self.scrolled_at;
                in_background(move |send| {
                    std::thread::sleep(Duration::from_millis(250));
                    send(Message::LoudEnough(now));
                })
            }
            Message::LoudEnough(at) if at != self.scrolled_at => Task::none(),
            Message::LoudEnough(_) => self.update(Message::SlideDone),
            Message::Slide(row, to) => {
                if let Some(open) = &mut self.settings {
                    open.hold(row, to);
                }
                Task::none()
            }
            Message::Explain(row) => {
                let says = self.settings.as_mut().and_then(|open| open.explain(row));
                self.voice.say(says.unwrap_or_default());
                Task::none()
            }
            Message::Explained(row) => {
                if let Some(open) = &mut self.settings {
                    open.no_more(row);
                }
                Task::none()
            }
            Message::SlideDone => {
                let say = self.settings.as_mut().and_then(menu::Open::slid);
                say.map_or_else(Task::none, |say| self.pick(say, false))
            }
            // Typing a password into the menu, where only Esc is a key.
            Message::Key(keyboard::Key::Named(key::Named::Escape)) if self.over.is_some() => {
                self.over = None;
                Task::none()
            }
            Message::Key(keyboard::Key::Named(key::Named::Escape))
                if self.settings.is_some() && self.question.is_some() =>
            {
                self.no_more_questions();
                in_background(|_| Client::stop(&paths::socket_path()))
            }
            Message::Key(keyboard::Key::Named(named))
                if self.settings.is_some()
                    && (self.types_in_the_menu() && named != key::Named::Escape) =>
            {
                Task::none()
            }
            Message::Key(keyboard::Key::Named(named)) if self.settings.is_some() => {
                let Some(open) = &mut self.settings else {
                    return Task::none();
                };
                match named {
                    key::Named::ArrowDown | key::Named::Tab => open.step(true),
                    key::Named::ArrowUp => open.step(false),
                    key::Named::ArrowLeft => open.along(false),
                    key::Named::ArrowRight => open.along(true),
                    key::Named::Escape => {
                        return match open.up() {
                            Some(does) => self.does(does),
                            None => self.close_the_settings(),
                        }
                    }
                    key::Named::Enter | key::Named::Space => {
                        let does = open.enter();
                        return self.does(does);
                    }
                    _ => {}
                }
                self.last_tab = open.name().to_string();
                Task::none()
            }
            Message::Key(keyboard::Key::Named(key::Named::Escape)) if self.searches => {
                self.stop_searching();
                self.match_input();
                Task::none()
            }
            Message::Key(keyboard::Key::Named(key::Named::Tab)) if self.searches => {
                match self.picked.and_then(|i| self.shown_matches().get(i)) {
                    Some(found) => self.take_in_the_line(found.say.clone()),
                    None => Task::none(),
                }
            }
            // Tab goes to each button and round again, and Enter presses it.
            Message::Key(keyboard::Key::Named(key::Named::Tab)) => {
                aloud::look().map(|pieces| Message::Reached(pieces, false))
            }
            Message::BackTab if self.types_in_the_menu() => Task::none(),
            Message::BackTab => match &mut self.settings {
                Some(open) => {
                    open.step(false);
                    self.last_tab = open.name().to_string();
                    Task::none()
                }
                None => aloud::look().map(|pieces| Message::Reached(pieces, true)),
            },
            Message::Reached(pieces, back) => {
                let next = by_tab::next(&pieces, self.on_a_button.as_ref(), back);
                self.keys_go_to(next)
            }
            Message::Key(keyboard::Key::Named(key::Named::Enter | key::Named::Space))
                if self.on_a_button.is_some() =>
            {
                aloud::look().map(Message::PressIt)
            }
            // Only one that is still there: "Yes" from before isn't meant.
            Message::PressIt(pieces) => {
                let now = self.on_a_button.as_ref();
                match now.and_then(|stop| by_tab::still_there(&pieces, stop)) {
                    Some(stop) => self.update(stop.does),
                    None => self.keys_go_to(None),
                }
            }
            Message::Key(keyboard::Key::Named(key::Named::Escape))
                if self.on_a_button.is_some() =>
            {
                self.keys_go_to(None)
            }
            Message::Key(keyboard::Key::Named(key::Named::F10)) => self.read_the_settings(),
            Message::Key(keyboard::Key::Named(key::Named::F1)) => self.open_the_help(HELP),
            Message::Key(keyboard::Key::Named(key::Named::F11)) => {
                self.update(Message::Fill("full"))
            }
            // The nearest thing goes first.
            Message::Key(keyboard::Key::Named(key::Named::Escape))
                if self.menu.is_some() || self.block.is_some() || !self.with_it.is_empty() =>
            {
                if self.menu.take().is_none() && self.block.take().is_none() {
                    self.with_it.clear();
                }
                Task::none()
            }
            // One key to stop: first what is running, then the window.
            Message::Key(keyboard::Key::Named(key::Named::Escape))
                if self.busy || self.question.is_some() =>
            {
                self.no_more_questions();
                self.then = None;
                self.doing = Some("Stopping".to_string());
                in_background(|_| Client::stop(&paths::socket_path()))
            }
            Message::Key(keyboard::Key::Named(key::Named::Escape)) if self.opened => {
                self.slim_again()
            }
            // On his own desktop Esc brings them back to theirs.
            Message::Key(keyboard::Key::Named(key::Named::Escape)) if self.around.has_his_own => {
                in_background(|_| place("away"))
            }
            Message::Key(keyboard::Key::Named(key::Named::Escape)) | Message::Close => iced::exit(),
            Message::Key(keyboard::Key::Named(
                named @ (key::Named::ArrowUp | key::Named::ArrowDown),
            )) if !self.shown_matches().is_empty() => {
                self.step_in_matches(named == key::Named::ArrowDown);
                Task::none()
            }
            // In several lines these go up and down in the text.
            Message::Key(keyboard::Key::Named(key::Named::ArrowUp | key::Named::ArrowDown))
                if self.is_tall() =>
            {
                Task::none()
            }
            // Not into a box that is there for something else.
            Message::Key(keyboard::Key::Named(key::Named::ArrowUp | key::Named::ArrowDown))
                if self.question.is_some() || self.after_a_secret =>
            {
                Task::none()
            }
            Message::Key(keyboard::Key::Named(key::Named::ArrowUp)) => self.recall(1),
            Message::Key(keyboard::Key::Named(key::Named::ArrowDown)) => self.recall(-1),
            Message::Key(keyboard::Key::Named(
                named @ (key::Named::PageUp | key::Named::PageDown),
            )) => {
                let step = if named == key::Named::PageUp {
                    -320.0
                } else {
                    320.0
                };
                operation::scroll_by(TALK, scrollable::AbsoluteOffset { x: 0.0, y: step })
            }
            Message::Key(_) => Task::none(),
            // A button, when they are at one.
            Message::Stray(text)
                if text == " "
                    && !self.types_in_the_menu()
                    && self
                        .settings
                        .as_ref()
                        .map_or(self.on_a_button.is_some(), |open| !open.is_asking()) =>
            {
                self.update(Message::Key(keyboard::Key::Named(key::Named::Space)))
            }
            Message::Rub => {
                let id = match &mut self.settings {
                    Some(open) if open.is_asking() => {
                        open.asks_here.pop();
                        MENU_ASK
                    }
                    Some(_) => return Task::none(),
                    None => {
                        self.input.pop();
                        INPUT
                    }
                };
                operation::focus(id).chain(operation::move_cursor_to_end(id))
            }
            Message::Stray(text) if self.question.is_some() || self.after_a_secret => {
                if let Some(answer) = self.choice_of(&text) {
                    return self.answer(answer);
                }
                if text.chars().all(|c| !c.is_control()) {
                    self.input.push_str(&text);
                }
                operation::focus(INPUT).chain(operation::move_cursor_to_end(INPUT))
            }
            Message::Stray(text) if self.settings.is_some() && self.shows_alone().is_none() => {
                if text.chars().all(|c| !c.is_control()) {
                    if let Some(open) = &mut self.settings {
                        let line = [open.asks_here.as_str(), text.as_str()].concat();
                        open.typed_there(line);
                    }
                }
                operation::focus(MENU_ASK).chain(operation::move_cursor_to_end(MENU_ASK))
            }
            Message::Stray(text) if self.settings.is_some() => {
                let hide = self.hide_the_menu();
                Task::batch([hide, self.update(Message::Stray(text))])
            }
            Message::Stray(text) => {
                self.leave_the_buttons();
                if let Some(answer) = self.button_of(&text) {
                    return self.say(answer);
                }
                self.selection.borrow_mut().clear();
                if text.chars().all(|c| !c.is_control()) {
                    self.input.push_str(&text);
                    self.match_input();
                }
                operation::focus(INPUT).chain(operation::move_cursor_to_end(INPUT))
            }
        }
    }

    /// How far from the left a picture in the bar has its middle.
    #[allow(clippy::cast_precision_loss)]
    fn middle_of(&self, corner: Corner) -> Option<f32> {
        const EDGE: f32 = 20.0;
        let wide = self.size.now().unwrap_or(FIRST).width;
        let (left, right) = look::beside_the_time();
        let shown = |side: Vec<Corner>| -> Vec<Corner> {
            let there = side.into_iter().filter(|c| self.beside_it(*c).is_some());
            there.collect()
        };
        let (left, right) = (shown(left), shown(right));
        let at = |side: &[Corner]| side.iter().position(|c| *c == corner);
        let [before, after] = self
            .around
            .beside_him
            .each_ref()
            .map(|name| to_a_side(name));
        let from_left = |n: usize| EDGE + before + (n as f32 + 0.5) * BESIDE;
        let from_right = |n: usize| wide - EDGE - after - ((right.len() - n) as f32 - 0.5) * BESIDE;
        at(&left).map(from_left).or(at(&right).map(from_right))
    }

    /// The picture whose own menu is open.
    fn shows_alone(&self) -> Option<Corner> {
        self.settings.as_ref().and_then(|open| open.alone)
    }

    fn closed_now(&self) -> Option<(Instant, Option<Corner>)> {
        Some((Instant::now(), self.shows_alone()))
    }

    fn ask_whether_it_fills(&mut self) -> Task<Message> {
        let Some(id) = self.window else {
            return Task::none();
        };
        if let Some(again) = &mut self.asks_the_size {
            *again = true;
            return Task::none();
        }
        self.asks_the_size = Some(false);
        let fills = window::is_maximized(id).then(move |maximized| {
            window::mode(id).map(move |mode| maximized || mode == window::Mode::Fullscreen)
        });
        fills.then(|fills| {
            in_background(move |send| send(Message::Fills(fills, Around::now(fills))))
        })
    }

    /// Whether this one was open until the press that is told about now.
    fn was_just_closed(&self, which: Option<Corner>) -> bool {
        let same = self.menu_closed.filter(|(_, closed)| *closed == which);
        same.is_some_and(|(at, _)| at.elapsed() < SAME_PRESS)
    }

    /// The pictures that someone wants in the bar, at its left and right end.
    fn at_the_ends(&self) -> [Element<'_, Message>; 2] {
        let (left, right) = look::beside_the_time();
        [left, right].map(|side| {
            let pictures = side.iter().filter_map(|corner| self.beside_it(*corner));
            iced::widget::Row::with_children(pictures)
                .align_y(iced::Center)
                .into()
        })
    }

    /// The top line. Both sides are as wide, so the time stays in the middle
    /// whatever stands at the ends. The rest of it is what to hold on to.
    fn strip<'a>(&'a self, [left, right]: [Element<'a, Message>; 2]) -> Element<'a, Message> {
        if self.around.one_bar {
            return space().height(6).into();
        }
        let hold = || {
            mouse_area(container(space().width(Fill)).height(Fill).width(Fill))
                .on_press(Message::Hold(true))
                .on_release(Message::Hold(false))
                .on_move(Message::Moves)
                .on_exit(Message::Drag)
                .on_double_click(Message::Fill("double"))
                .interaction(mouse::Interaction::Grab)
        };
        // The desktop draws its arrow there, over this window.
        let room = |at_the_right: bool| {
            let there = self.around.arrow_at_the_right == Some(at_the_right);
            space().width(if there { ARROW } else { 0.0 })
        };
        let ends = [
            row![room(false), self.arrow_to(false), left, hold()],
            row![hold(), right, self.arrow_to(true), room(true)],
        ];
        let [left, right] = ends.map(|end| end.width(Fill).align_y(iced::Center));
        row![left, self.time(), right]
            .height(28)
            .align_y(iced::Center)
            .into()
    }

    /// To the desktop beside his own, with what it is called.
    fn arrow_to(&self, right: bool) -> Option<Element<'_, Message>> {
        let name = &self.around.beside_him[usize::from(right)];
        if name.is_empty() {
            return None;
        }
        let shown = talkos_core::core::text::shorten(name, 16);
        let says = match right {
            true => format!("{shown}  ›"),
            false => format!("‹  {shown}"),
        };
        let press = button(text(says).size(13).width(Fill).align_x(iced::Center))
            .named(t!("window.to_desktop", name = name))
            .padding(Padding::from([4, 8]))
            .width(to_a_side(name) - 6.0)
            .on_press(Message::ToASide(right))
            .style(|_, status| button::Style {
                background: Some(Background::Color(match status {
                    button::Status::Hovered | button::Status::Pressed => look::line(),
                    _ => look::field(),
                })),
                text_color: look::ink(),
                border: border::rounded(13),
                ..button::Style::default()
            });
        let gap = space().width(6.0);
        Some(match right {
            true => row![gap, press].into(),
            false => row![press, gap].into(),
        })
    }

    /// How it is now: from the menu while that is open, because it is looked
    /// at more often.
    fn beside_it(&self, corner: Corner) -> Option<Element<'_, Message>> {
        let is = |icon: &&Icon| icon.picture.corner() == corner;
        let open = self.settings.as_ref().map(|open| &open.menu);
        let shown = open.map_or(&[][..], |menu| match menu.in_the_bar.is_empty() {
            true => &menu.icons,
            false => &menu.in_the_bar,
        });
        let icon = shown
            .iter()
            .find(is)
            .or_else(|| self.now.beside.iter().find(is))?;
        let down = self.shows_alone() == Some(corner);
        let press = button(pictures::draw(icon.picture, look::clock()))
            .named(icon.about.as_str())
            .padding(Padding::from([
                (28.0 - pictures::SIZE) / 2.0,
                (BESIDE - pictures::SIZE) / 2.0,
            ]))
            .on_press(Message::Beside(corner, false))
            .style(move |_, status| button::Style {
                background: (down
                    || matches!(status, button::Status::Hovered | button::Status::Pressed))
                .then_some(Background::Color(look::line())),
                border: border::rounded(12),
                ..button::Style::default()
            });
        let press = mouse_area(press).on_right_press(Message::Beside(corner, true));
        Some(press.into())
    }

    fn leave_the_buttons(&mut self) {
        self.on_a_button = None;
        by_tab::keys_are_on(None);
    }

    /// To that button, or to the line to type in.
    fn keys_go_to(&mut self, stop: Option<by_tab::Stop>) -> Task<Message> {
        by_tab::keys_are_on(stop.as_ref());
        let away = stop.as_ref().map_or(0.0, |stop| stop.out_of_sight);
        self.on_a_button = stop;
        let to = match self.on_a_button {
            Some(_) => NOWHERE,
            None => INPUT,
        };
        operation::focus(to).chain(operation::scroll_by(
            TALK,
            scrollable::AbsoluteOffset { x: 0.0, y: away },
        ))
    }

    fn read_the_settings(&mut self) -> Task<Message> {
        self.leave_the_buttons();
        self.menu = None;
        // They open while he works, as they were a moment ago. What is pressed
        // there waits its turn.
        if self.busy {
            let Some(menu) = self.last_menu.clone() else {
                self.not_yet = Some(t!("window.opens_after_this"));
                return Task::none();
            };
            self.settings = Some(menu::Open::new(menu, &self.last_tab));
            return Task::batch([operation::focus(NOWHERE), self.show_the_menu()]);
        }
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        self.menu_comes = true;
        let reads = in_background(move |send| {
            let menu = match client.0.lock() {
                Ok(mut client) => client.menu().map_err(|e| e.to_string()),
                Err(_) => Err(t!("window.i_lost_my_place_close_me").to_string()),
            };
            send(Message::SettingsAre(menu));
        });
        let Some(menu) = self.last_menu.clone() else {
            return reads;
        };
        self.settings = Some(menu::Open::new(menu, &self.last_tab));
        Task::batch([operation::focus(NOWHERE), self.show_the_menu(), reads])
    }

    /// What was typed on a page of the menu is answered there.
    fn ask_there(&mut self) -> Task<Message> {
        let Some(open) = self.settings.as_mut().filter(|_| !self.busy) else {
            return Task::none();
        };
        let text = open.asks_here.trim().to_string();
        if text.is_empty() {
            return Task::none();
        }
        open.asks_here.clear();
        open.says = Some(t!("window.one_moment").to_string());
        let here = open.here();
        self.asked_there = true;
        self.pick_with(false, move |client| client.ask_there(here, &text))
    }

    /// F1, and "help" in words. The same key closes it again.
    fn open_the_help(&mut self, part: &str) -> Task<Message> {
        if self.settings.as_ref().is_some_and(|open| open.helps) {
            return self.close_the_settings();
        }
        let part = match part == ABOUT {
            true => ABOUT,
            false => HELP,
        };
        let hide = self.hide_the_menu();
        let Some(menu) = self.last_menu.clone() else {
            self.helps_with = Some(part);
            return Task::batch([hide, self.read_the_settings()]);
        };
        // Nothing in it changes from one minute to the next.
        self.settings = Some(menu::Open::help(menu, part));
        Task::batch([hide, operation::focus(NOWHERE), self.show_the_menu()])
    }

    /// The chats are read again before they are shown: one of them may be
    /// deleted by then.
    fn keep_the_menu(&mut self, menu: &Menu) {
        let mut menu = menu.clone();
        for tab in menu.tabs.iter_mut().filter(|tab| tab.name == "chats") {
            tab.sections.clear();
        }
        self.last_menu = Some(menu);
    }

    fn close_the_settings(&mut self) -> Task<Message> {
        // A question that was left there got no yes.
        if self.settings.as_ref().is_some_and(menu::Open::asks) && !self.busy {
            if let Some(client) = self.client.clone() {
                std::thread::spawn(move || {
                    if let Ok(mut client) = client.0.lock() {
                        let _ = client.pick("no");
                    }
                });
            }
        }
        Task::batch([
            self.hide_the_menu(),
            operation::focus(INPUT),
            self.slim_again(),
        ])
    }

    /// What a press or a key in the menu came down to.
    fn does(&mut self, does: menu::Does) -> Task<Message> {
        match does {
            // What is in it now may need more room, or less.
            menu::Does::Nothing if self.shows_alone().is_some() => self.show_the_menu(),
            menu::Does::Nothing => Task::none(),
            menu::Does::Tell(says) => {
                self.voice.say(says);
                Task::none()
            }
            menu::Does::Pick(say) => self.pick(say, false),
            menu::Does::Show(say) => self.pick(say, true),
            menu::Does::Say(say) => self.update(Message::FromMenu(say)),
            menu::Does::Ask => self.ask_there(),
            menu::Does::Write(say) => self.update(Message::Write(say)),
            menu::Does::Leave(say) => {
                let hide = self.hide_the_menu();
                let pressed = self.say_or_run(say, How::Pressed);
                Task::batch([hide, operation::focus(INPUT), pressed])
            }
            // Going back from a question is a no, so that a yes to something
            // else can't be taken for one to this.
            menu::Does::Back(true) => self.pick("no".to_string(), false),
            menu::Does::Back(false) => self.does(menu::Does::Nothing),
        }
    }

    /// For as long as something from the menu is at work, and a moment longer.
    fn menu_has_to_stay(&self) -> bool {
        const MOMENT: Duration = Duration::from_millis(1500);
        self.busy
            || self.question.is_some()
            || self.menu_stays.is_some_and(|at| at.elapsed() < MOMENT)
    }

    fn is_choosing(&self) -> bool {
        self.menu_stays.is_some_and(|until| until > Instant::now())
    }

    /// The menu has a line of its own while a password or a key is needed.
    fn types_in_the_menu(&self) -> bool {
        self.settings.is_some()
            && (self.question.is_some() || self.after_a_secret || self.hidden().is_some())
    }

    /// Let someone point at a folder, in the box that the desktop has for it.
    fn choose_a_folder(&mut self, what_for: &str, in_the_menu: bool) -> Task<Message> {
        let (title, start) = match what_for == read_in::CHOOSE {
            true => (t!("window.which_folder"), "read my folder "),
            false => (t!("window.save_where"), save_it::ALWAYS),
        };
        let how = ["--file-selection", "--directory", "--title", title];
        let how = how.map(str::to_string).to_vec();
        self.choose(how, in_the_menu, move |folder| format!("{start}{folder}"))
    }

    /// The usual window for saving, with the name it has now.
    fn choose_a_name(&mut self, what: &str) -> Task<Message> {
        let name = std::path::Path::new(what).file_name().unwrap_or_default();
        let how = vec![
            "--file-selection".to_string(),
            "--save".to_string(),
            "--title".to_string(),
            t!("window.save_where").to_string(),
            format!("--filename={}", name.to_string_lossy()),
        ];
        let (what, name) = (what.to_string(), name.to_string_lossy().into_owned());
        self.menu_stays = Some(Instant::now() + Duration::from_secs(600));
        in_background(move |send| {
            let asked = ask_where::to_save(t!("window.save_where"), t!("window.save_there"), &name);
            let place = asked.map_or_else(
                |_| chosen_with(how),
                |place| place.map(|place| place.to_string_lossy().into_owned()),
            );
            let says = place.map(|place| save_it::put_there(&what, &place));
            send(Message::Chosen(says, false));
        })
    }

    fn choose(
        &mut self,
        how: Vec<String>,
        in_the_menu: bool,
        says: impl Fn(&str) -> String + Send + 'static,
    ) -> Task<Message> {
        self.menu_stays = Some(Instant::now() + Duration::from_secs(600));
        in_background(move |send| {
            let place = chosen_with(how);
            send(Message::Chosen(
                place.map(|place| says(&place)),
                in_the_menu,
            ));
        })
    }

    /// Change one thing, and read again how everything is set.
    fn pick(&mut self, say: String, shows: bool) -> Task<Message> {
        if [read_in::CHOOSE, save_it::CHOOSE].contains(&say.as_str()) {
            return self.choose_a_folder(&say, self.settings.is_some());
        }
        // Pressed while the last one still works: that one counts then.
        if self.busy && self.settings.is_some() {
            self.picked_next = Some((say, shows));
            return Task::none();
        }
        self.pick_with(shows, move |client| client.pick(&say))
    }

    fn pick_with(
        &mut self,
        shows: bool,
        ask: impl FnOnce(&mut Client) -> std::io::Result<(Reply, Status)> + Send + 'static,
    ) -> Task<Message> {
        let Some(client) = self.client.clone().filter(|_| !self.busy) else {
            return Task::none();
        };
        self.busy = true;
        self.picks = true;
        self.shows = shows;
        self.waiting.store(true, Ordering::Relaxed);
        in_background(move |send| {
            let done = match client.0.lock() {
                Ok(mut client) => ask(&mut client).and_then(|(reply, status)| {
                    // A window needs a moment to be where it was sent.
                    std::thread::sleep(Duration::from_millis(120));
                    Ok((Box::new(reply), status, client.menu()?))
                }),
                Err(_) => Err(std::io::Error::other(t!("window.i_lost_my_place"))),
            };
            send(Message::Picked(done.map_err(|e| e.to_string())));
        })
    }

    /// The time, which is also the button for everything that can be set. Its
    /// color means nothing: the menu says where questions go. Without the time
    /// three small lines stay there, so that there is always a way in.
    fn time(&self) -> Element<'_, Message> {
        let clock = if self.status.counts_to_24 {
            "%-H:%M"
        } else {
            "%-I:%M %p"
        };
        let (color, gone) = (look::clock(), look::is_clock_gone());
        let alone = self.shows_alone().is_some();
        let open = self.settings.is_some() && !alone || self.menu_comes;
        let shows: Element<'_, Message> = match gone {
            true => {
                let line = || {
                    container(space().width(16).height(2)).style(move |_| container::Style {
                        background: Some(Background::Color(color)),
                        border: border::rounded(1),
                        ..container::Style::default()
                    })
                };
                container(column![line(), line(), line()].spacing(3))
                    .padding(Padding::from([4, 0]))
                    .into()
            }
            // A piece with a color of its own is a text of its own.
            false => row(in_pieces(&said_at::now().format(clock).to_string()).map(
                |(part, said)| {
                    text(said)
                        .size(14)
                        .color_maybe(look::time_part(part, open))
                        .into()
                },
            ))
            .into(),
        };
        let time = said_at::now().format(clock).to_string();
        let (left, right) = match self.around.time_opens_calendar {
            true => (Message::Calendar, Message::Settings),
            false => (Message::Settings, Message::Calendar),
        };
        let time = button(shows)
            .named(t!("window_aloud.time", time = time))
            .padding(Padding::from([2, 14]))
            .on_press(left)
            .style(move |_, status| {
                let lit =
                    open || matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: lit.then_some(Background::Color(look::line())),
                    // Any color they picked stays readable on it.
                    text_color: if lit { look::clock_when_lit() } else { color },
                    border: border::rounded(12).width(1).color(match open {
                        true => look::accent(),
                        false => Color::TRANSPARENT,
                    }),
                    ..button::Style::default()
                }
            });
        mouse_area(time).on_right_press(right).into()
    }

    fn height(&self) -> f32 {
        self.size.now().map_or(FIRST.height, |size| size.height)
    }

    /// A window that is only a line has no room for an answer.
    fn open_for_an_answer(&mut self) -> Task<Message> {
        let along = matches!(self.side.as_deref(), Some("top" | "bottom"));
        if self.opened || !along || self.height() >= TOO_LOW {
            return Task::none();
        }
        self.opened = true;
        in_background(|_| place("open"))
    }

    /// A line has no room for the hello either, and mostly that is fine.
    fn show_the_news(&mut self) -> Task<Message> {
        // Both are told a moment after the window is there.
        if !self.unseen || self.side.is_none() || self.size.now().is_none() {
            return Task::none();
        }
        self.unseen = false;
        self.open_for_an_answer()
    }

    /// The menu in a window of its own, as big as what is in it.
    fn show_the_menu(&mut self) -> Task<Message> {
        let Some(open) = &self.settings else {
            return Task::none();
        };
        let size = open.size();
        // Asking again for what it has makes the desktop place it again, and
        // the picture gets stretched when two changes follow each other.
        let same = self.menu_size.replace((size, look::size())) == Some((size, look::size()));
        if let Some(id) = self.menu_window {
            return match same {
                true => Task::none(),
                false => window::resize(id, size),
            };
        }
        let (id, opening) = window::open(window::Settings {
            size,
            ..any_window()
        });
        self.menu_window = Some(id);
        opening.map(|_| Message::Opened)
    }

    fn hide_the_menu(&mut self) -> Task<Message> {
        self.settings = None;
        self.menu_window
            .take()
            .map_or_else(Task::none, window::close)
    }

    fn slim_again(&mut self) -> Task<Message> {
        if !self.opened || self.busy || self.question.is_some() {
            return Task::none();
        }
        self.opened = false;
        Task::batch([self.hide_the_menu(), in_background(|_| place("settle"))])
    }

    /// Show what a command asks, or take it away when it went on.
    fn ask(&mut self, question: Option<Question>) -> Task<Message> {
        let open = self.question.as_ref().map(|(q, _)| q.id);
        let question = question.filter(|q| q.id != self.answered);
        if question.as_ref().map(|q| q.id) == open {
            return Task::none();
        }
        let Some(question) = question else {
            // Someone else answered, or it gave up waiting.
            let hidden = self.question.take().is_some_and(|(q, _)| q.hidden);
            if hidden && self.busy {
                self.after_a_secret = true;
                self.answered_at = Some((Instant::now(), self.printed()));
            }
            return Task::none();
        };
        // What was on its way into the line has nothing to do with it.
        let typed = std::mem::take(&mut self.input);
        if !self.after_a_secret && !typed.trim().is_empty() {
            self.kept = typed;
        }
        // A password that is typed again while the program still thinks.
        self.matches = Matches::default();
        self.menu = None;
        self.after_a_secret = question.hidden;
        let password = question.password;
        self.question = Some((question, Instant::now()));
        let front = match self.focused {
            true => Task::none(),
            // The keys would go to whatever is in front. For a yes or no the
            // window stays where it is: a stray key could be the answer.
            false if password => in_background(|_| to_front()),
            false => in_background(|_| point_out()),
        };
        if self.settings.is_some() {
            return operation::focus(MENU_LINE);
        }
        let open = self.open_for_an_answer();
        Task::batch([operation::focus(INPUT), self.show_newest(), front, open])
    }

    /// Bring the answer to the command. It isn't kept here either.
    fn answer(&mut self, words: String) -> Task<Message> {
        let Some((question, _)) = &self.question else {
            return Task::none();
        };
        // An empty line is a yes to "[Y/n]", and nobody said that.
        let is_no_answer = question.hidden || !question.choices.is_empty();
        if self.is_too_soon() || words.is_empty() && is_no_answer {
            return Task::none();
        }
        let id = question.id;
        self.answered = id;
        self.after_a_secret = question.hidden;
        self.answered_at = Some((Instant::now(), self.printed()));
        self.question = None;
        keys::wipe(&mut self.input);
        let words = Secret::new(words);
        in_background(move |_| Client::answer(&paths::socket_path(), id, &words))
    }

    /// How long a click is enough. Not beside a box that asks for a password.
    fn open_now(&self) -> Option<u64> {
        let asks = self.question.as_ref().is_some_and(|(q, _)| q.password);
        self.now.open_for.filter(|_| !asks)
    }

    fn printed(&self) -> String {
        let job = self.now.job.as_ref();
        job.map_or(String::new(), |job| job.output.clone())
    }

    /// The password was taken, and the rest of the job may take minutes. So
    /// "how far is it?" can be typed again, and seen.
    fn the_job_goes_on(&mut self) {
        let goes_on = self.answered_at.as_ref().is_some_and(|(since, then)| {
            // A wrong password is asked for again within that time.
            since.elapsed() > Duration::from_secs(4) && self.printed() != *then
        });
        // Half a password stays hidden until it is gone.
        if goes_on && self.question.is_none() && self.input.is_empty() {
            self.after_a_secret = false;
            self.answered_at = None;
        }
    }

    /// The command is over. What is still in the line may be half a password,
    /// so it goes, and what was there before comes back.
    fn no_more_questions(&mut self) {
        // It may have been a password.
        if self.question.take().is_some() || std::mem::take(&mut self.after_a_secret) {
            keys::wipe(&mut self.input);
        }
        self.after_a_secret = false;
        self.answered_at = None;
        if self.input.is_empty() {
            self.input = std::mem::take(&mut self.kept);
        }
    }

    /// The question has only just come up. A key or a click in that moment was
    /// meant for something else.
    fn is_too_soon(&self) -> bool {
        const A_MOMENT: Duration = Duration::from_millis(700);
        let since = self.question.as_ref().map(|(_, since)| since.elapsed());
        since.is_some_and(|since| since < A_MOMENT)
    }

    /// The number of a button under a question.
    fn choice_of(&self, typed: &str) -> Option<String> {
        let (question, _) = self.question.as_ref()?;
        if !self.input.is_empty() || self.is_too_soon() {
            return None;
        }
        let number = typed.parse::<usize>().ok()?.checked_sub(1)?;
        question.choices.get(number).map(|(_, types)| types.clone())
    }

    /// A command runs, whether this window asked for it or one before it.
    /// The newest answer is a whole one, also while something beside it goes on.
    fn stays_as_it_is(&self) -> bool {
        self.picks && self.question.is_none() || !self.is_working()
    }

    fn is_working(&self) -> bool {
        self.busy || self.client.is_none() && self.now.job.is_some() || self.question.is_some()
    }

    /// While Paco waits for a yes or a no, or asks which of a few was meant,
    /// the number of a button is enough.
    /// For any other question a number may be the answer itself.
    fn button_of(&self, typed: &str) -> Option<String> {
        let reply = self.reply.as_ref()?;
        // No key starts with a number, so a number there is a button as well.
        let by_key = reply.by_key
            || reply.secret.is_some()
            || reply.asks && reply.choices.first().is_some_and(is_a_yes);
        if !by_key || !self.input.is_empty() || self.busy || typed.len() != 1 {
            return None;
        }
        let number = typed.parse::<usize>().ok()?.checked_sub(1)?;
        reply.choices.get(number).map(|choice| choice.say.clone())
    }

    /// Everything that can be selected, in the order it is read.
    fn pieces(&self) -> Vec<(Piece, &str)> {
        let mut all: Vec<(Piece, &str)> = Vec::new();
        for exchange in self.in_the_window() {
            let place = self.place(exchange.number);
            all.push(((place, ASKED), &exchange.asked));
            all.extend(in_parts(place, &exchange.answer));
            if let Some(details) = &exchange.details {
                let details = self.the_lines(details, &exchange.all_details, place);
                all.push(((place, DETAILS), details));
            }
        }
        let place = self.place(self.number);
        all.push(((place, ASKED), &self.asked));
        match &self.reply {
            Some(reply) => {
                all.extend(in_parts(place, &reply.text));
                if let Some(details) = &reply.details {
                    let details = self.the_lines(details, &reply.all_details, place);
                    all.push(((place, DETAILS), details));
                }
            }
            None => all.push(((place, ANSWER), &self.streaming)),
        }
        all.retain(|(_, text)| !text.is_empty());
        all.sort_by_key(|(piece, _)| *piece);
        all
    }

    /// What stands there now: the end of it, or all.
    fn the_lines<'a>(&self, details: &'a str, all: &'a Option<String>, place: i64) -> &'a str {
        match (all, above(details)) {
            (Some(all), _) if self.all_shown == Some(place) => all,
            (Some(_), Some((_, rest))) => rest,
            _ => details,
        }
    }

    /// Where an exchange stands from top to bottom.
    fn place(&self, number: i64) -> i64 {
        if self.status.newest_at_bottom {
            number
        } else {
            -number
        }
    }

    fn selected(&self) -> Option<String> {
        let selection = self.selection.borrow();
        if selection.is_empty() {
            return None;
        }
        let text = selection.text(self.pieces().into_iter());
        (!text.is_empty()).then_some(text)
    }

    /// For the clipboard: an answer as it is, and of what was shown with it
    /// only the commands, when it has any.
    fn text_of(&self, piece: Piece) -> Option<String> {
        // Under his name is all he said, with the code.
        if piece.1 == ANSWER {
            return match piece.0 == self.place(self.number) {
                true => self.reply.as_ref().map(|reply| reply.text.clone()),
                false => {
                    let mut past = self.past.iter();
                    let said = past.find(|one| self.place(one.number) == piece.0);
                    said.map(|one| one.answer.clone())
                }
            };
        }
        if piece.1 == DETAILS {
            // All of it, also what isn't open.
            let now = piece.0 == self.place(self.number);
            let all = match now {
                true => self.reply.as_ref().and_then(|r| r.all_details.clone()),
                false => {
                    let mut past = self.past.iter();
                    let one = past.find(|one| self.place(one.number) == piece.0);
                    one.and_then(|one| one.all_details.clone())
                }
            };
            if let Some(all) = all {
                return Some(only_commands(&all).unwrap_or(all));
            }
        }
        let pieces = self.pieces();
        let (_, text) = pieces.iter().find(|(p, _)| *p == piece)?;
        Some(match piece.1 {
            DETAILS => only_commands(text).unwrap_or_else(|| text.to_string()),
            _ => text.to_string(),
        })
    }

    /// The conversation from the service, in place of the one here.
    fn show_talk(&mut self, talk: &[Said]) {
        if talk.is_empty() {
            // All of it was deleted, so the arrow up doesn't bring it back.
            self.said.clear();
        }
        self.selection.borrow_mut().clear();
        self.shown = SHOWN;
        self.past = talk
            .iter()
            .map(|said| {
                self.number += 1;
                let (details, all_details) = said.things.shown();
                Exchange {
                    number: self.number,
                    at: said.at,
                    asked: said.asked.clone(),
                    answer: said.answer.clone(),
                    details,
                    all_details,
                    bash: said.bash,
                    file: false,
                    brought: said.brought.clone(),
                    cloud: said.cloud.clone(),
                    pictures: said.things.pictures.clone(),
                    credit: None,
                    read: said.things.read,
                    from_where: said.things.from_where.clone(),
                    choices: said.things.choices.clone(),
                    offered: said.things.offered.clone(),
                    picked: said.things.picked.clone(),
                    changed: said.things.changed.clone(),
                }
            })
            .collect();
        self.number += 1;
    }

    fn show_newest(&mut self) -> Task<Message> {
        self.reading = false;
        self.news = false;
        self.away = 0.0;
        operation::scroll_to(TALK, scrollable::AbsoluteOffset { x: 0.0, y: 0.0 })
    }

    /// Everything in another size, at once. What the pointer is on stays
    /// under it.
    fn zoom(&mut self, size: f32) -> Task<Message> {
        self.zoomed = Some(Instant::now());
        let was = look::own_size();
        if (size - was).abs() > 0.001 {
            let at = POINTER.lock().map(|at| *at).unwrap_or_default();
            let view = self.talk_view.filter(|_| self.away > NEAR);
            self.hold = view.and_then(|view| {
                let above = match self.end_is_held() {
                    true => view.absolute_offset_reversed().y,
                    false => view.absolute_offset().y,
                };
                let down = at.y - view.bounds().y;
                let share = (above + down) / view.content_bounds().height.max(1.0);
                share.is_finite().then_some((share, at.y * was / size))
            });
            look::resize(size);
        }
        in_background(|send| {
            std::thread::sleep(SIZE_SHOWN + Duration::from_millis(20));
            send(Message::ZoomSeen);
        })
    }

    /// A slim window grows with its letters, and shrinks with them again. Only
    /// after the last of several steps: the picture gets stretched when two
    /// changes follow each other.
    /// Right after the change, sizes would still be counted in the old one.
    fn settle_the_size(&mut self) -> Task<Message> {
        // The slimmest line still has to hold the words, however big they are.
        let hold = match self.window {
            Some(id) => window::set_min_size(id, Some(least(1.0))),
            None => Task::none(),
        };
        let Some(slim) = self.slim_was.take().filter(|_| !self.opened) else {
            return hold;
        };
        let fit = match (self.side.as_deref(), self.window, self.size.now()) {
            (Some("top" | "bottom"), _, _) => in_background(|_| {
                std::thread::sleep(Duration::from_millis(100));
                place("settle");
            }),
            (None | Some("free"), Some(id), Some(now)) => {
                window::resize(id, Size::new(now.width, slim))
            }
            _ => Task::none(),
        };
        Task::batch([hold, fit])
    }

    fn end_is_held(&self) -> bool {
        self.status.newest_at_bottom != self.reading
    }

    fn scrolled(&mut self, view: &scrollable::Viewport) -> Task<Message> {
        let before = self.talk_view.replace(*view);
        if let Some((share, pointer)) = self.hold {
            // The first word after another size is how long it is now.
            let same = before.is_some_and(|before| {
                (before.content_bounds().height - view.content_bounds().height).abs() < 0.5
            });
            if !same {
                self.hold = None;
                let all = view.content_bounds().height;
                let most = (all - view.bounds().height).max(0.0);
                let above = (share * all - (pointer - view.bounds().y)).clamp(0.0, most);
                let y = if self.end_is_held() {
                    most - above
                } else {
                    above
                };
                return operation::scroll_to(TALK, scrollable::AbsoluteOffset { x: 0.0, y });
            }
        }
        // The offset counts from the end that the view holds on to.
        let (held, other) = (view.absolute_offset().y, view.absolute_offset_reversed().y);
        self.away = if self.reading { other } else { held };
        if self.away <= NEAR {
            self.news = false;
        }
        let hold_on = |y| operation::scroll_to(TALK, scrollable::AbsoluteOffset { x: 0.0, y });
        if self.busy && !self.reading && self.away > NEAR {
            self.reading = true;
            return hold_on(other);
        }
        if self.reading && self.away <= 1.0 {
            self.reading = false;
            return hold_on(0.0);
        }
        Task::none()
    }

    /// Nothing goes on until someone types something here.
    fn waits_for_someone(&self) -> bool {
        self.question.is_some() || self.hidden().is_some()
    }

    /// From 0 up to 1 and back, once, in the first moment of a question.
    fn swell(&self) -> f32 {
        const LONG: f32 = 0.9;
        let since = self
            .question
            .as_ref()
            .map(|(_, since)| since.elapsed().as_secs_f32());
        match since.filter(|since| *since < LONG && !self.still) {
            // Never quite 0 before it's over, so that it isn't cut short.
            Some(since) => (since / LONG * std::f32::consts::PI).sin().max(0.01),
            None => 0.0,
        }
    }

    /// What the hidden box asks for, while it is open.
    fn hidden(&self) -> Option<&str> {
        let page = self.settings.as_ref().and_then(|open| open.page.as_deref());
        let page = page.and_then(|page| page.secret.as_deref());
        page.or_else(|| self.reply.as_ref()?.secret.as_deref())
    }

    /// Whether this is a key, or on its way to be one.
    fn is_secret(&self, typed: &str) -> bool {
        self.hidden().is_some() && !keys::is_talk(typed) || keys::is_a_key(typed)
    }

    /// Nothing of what is typed now may be seen.
    fn is_secure(&self) -> bool {
        match &self.question {
            Some((question, _)) => question.hidden,
            None => self.after_a_secret || self.is_secret(&self.input),
        }
    }

    /// More than fits one line.
    fn is_tall(&self) -> bool {
        let wide = self.size.now().map_or(FIRST.width, |size| size.width) - 150.0;
        let letters = self.input.chars().count() as f32;
        !self.is_secure() && (self.input.contains('\n') || letters * 11.0 > wide)
    }

    /// After anything that changed the text from outside of the box: a word
    /// said before, a password that is over, a message that went out.
    fn same_in_the_box(&mut self, was_secure: bool) -> Task<Message> {
        let secure = self.is_secure();
        let text = if secure { "" } else { self.input.as_str() };
        if self.editor.text() != text {
            self.editor = text_editor::Content::with_text(text);
            let end = text_editor::Motion::DocumentEnd;
            self.editor.perform(text_editor::Action::Move(end));
        }
        // That looks through all programs, so not for each letter.
        let lines = text.matches('\n').count();
        if lines != self.lines {
            self.lines = lines;
            self.in_bash = lines > 0 && bash_or_talk::is_bash(text);
        }
        match secure == was_secure || self.settings.is_some() {
            true => Task::none(),
            // It is another box now, and the keys go on in it.
            false => operation::focus(INPUT).chain(operation::move_cursor_to_end(INPUT)),
        }
    }

    /// Whoever hears the window is told what came by itself, and how it looks
    /// now. Costs nothing while nobody does.
    fn is_told(&mut self, only_seen: bool) -> Task<Message> {
        if !self.voice.listens() {
            return Task::none();
        }
        for words in self.news_to_tell() {
            self.voice.say(words);
        }
        self.changed |= !only_seen;
        if self.looks || !std::mem::take(&mut self.changed) {
            return Task::none();
        }
        self.looks = true;
        aloud::look().map(Message::Seen)
    }

    /// What is there now and wasn't told yet.
    fn news_to_tell(&mut self) -> Vec<String> {
        let mut news = Vec::new();
        let hello = self.client.is_some() && self.reply.is_none();
        if hello && self.told.greeting != self.greeting {
            // What he adds a moment later is said without the rest again.
            let new = self.greeting.strip_prefix(self.told.greeting.as_str());
            news.push(new.unwrap_or(&self.greeting).trim().to_string());
            self.told.greeting = self.greeting.clone();
        }
        if let Some((question, _)) = &self.question {
            if self.told.question != question.id {
                self.told.question = question.id;
                let choices = question.choices.iter().map(|(label, _)| label.as_str());
                news.push(waits_for(question));
                news.extend(aloud::choices(choices));
            }
        }
        if self.told.not_yet != self.not_yet {
            self.told.not_yet = self.not_yet;
            news.extend(self.not_yet.map(str::to_string));
        }
        if let Some(reply) = self.reply.as_ref().filter(|_| !self.busy) {
            // When he reads his answers himself, two voices would be at it.
            let answer = (self.number, reply.text.clone());
            if self.told.answer != answer {
                self.told.answer = answer;
                news.extend((!self.status.speaks).then(|| aloud::answer(reply)));
            }
        }
        // The match that Enter takes. The keys stay in the line.
        let picked = self.picked.and_then(|at| self.shown_matches().get(at));
        let picked = picked.map_or_else(String::new, |found| found.label.clone());
        if self.told.picked != picked {
            if !picked.is_empty() {
                news.push(t!("window_aloud.picked", what = picked));
            }
            self.told.picked = picked;
        }
        let open = self.settings.as_ref();
        let menu = open.and_then(|open| match (&open.page, &open.says) {
            (Some(page), _) => Some(aloud::answer(page)),
            (None, says) => says.clone(),
        });
        let menu = menu.unwrap_or_default();
        if self.told.in_the_menu != menu {
            self.told.in_the_menu.clone_from(&menu);
            news.push(menu);
        }
        let last = self.told.doing.as_ref();
        if let Some(doing) = self.doing.as_ref().filter(|_| self.busy) {
            if last.is_none_or(|(was, at)| was != doing && at.elapsed() > HOW_FAR) {
                self.told.doing = Some((doing.clone(), Instant::now()));
                news.push(doing.clone());
            }
        } else if !self.busy {
            self.told.doing = None;
        }
        news
    }

    fn match_input(&mut self) {
        self.picked = None;
        if self.is_secret(&self.input) {
            return;
        }
        let text = self.input.clone();
        if self.searches {
            let to_24 = self.status.counts_to_24;
            self.ask_while_typing(Typed::Earlier(text, to_24));
        } else if text.trim().is_empty() || text.contains('\n') {
            self.matches = Matches::default();
        } else {
            self.ask_while_typing(Typed::New(text));
        }
    }

    fn ask_while_typing(&self, what: Typed) {
        if let Some(typing) = &self.typing {
            let _ = typing.send(what);
        }
    }

    fn stop_searching(&mut self) {
        self.searches = false;
        self.picked = None;
        self.matches = Matches::default();
    }

    /// To be changed first. Nothing runs before Enter.
    fn take_in_the_line(&mut self, command: String) -> Task<Message> {
        self.stop_searching();
        self.input = command;
        operation::focus(INPUT).chain(operation::move_cursor_to_end(INPUT))
    }

    fn step_in_matches(&mut self, down: bool) {
        let last = self.shown_matches().len().saturating_sub(1);
        self.picked = match (down, self.picked) {
            (true, None) => Some(0),
            (true, Some(i)) => Some((i + 1).min(last)),
            (false, Some(i)) => i.checked_sub(1),
            (false, None) => None,
        };
    }

    /// Matches are for something new. While a question waits, the text is the
    /// answer to it.
    fn shown_matches(&self) -> &[Match] {
        let asked = self.reply.as_ref().is_some_and(|reply| reply.asks);
        let for_something_new = !self.input.trim().is_empty() && !asked;
        if self.busy || !for_something_new && !self.searches {
            return &[];
        }
        // A few, so that the talk keeps most of the room.
        let (part, up_to) = if self.searches { (0.7, 12) } else { (0.4, 5) };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let most = ((self.height() * part / 38.0) as usize).clamp(2, up_to);
        let found = &self.matches.found;
        &found[..found.len().min(most)]
    }

    fn say(&mut self, words: String) -> Task<Message> {
        self.say_or_run(words, How::Typed)
    }

    fn say_or_run(&mut self, words: String, how: How) -> Task<Message> {
        if words.is_empty() {
            return Task::none();
        }
        if self.busy {
            keys::wipe(&mut self.input);
            self.matches = Matches::default();
            self.picked = None;
            // "How far is it?" is no use when it is over. The rest waits.
            return in_background(move |send| {
                let answer = Client::aside(&paths::socket_path(), &words);
                send(Message::Aside(words, answer.map(Box::new)));
            });
        }
        // It stays in the line until it can go, so that nobody wonders where
        // it went.
        if self.client.is_none() {
            self.early = Some(words);
            return self.find_him();
        }
        if [read_in::CHOOSE, save_it::CHOOSE].contains(&words.as_str()) {
            return self.choose_a_folder(&words, false);
        }
        let buttons = self.reply.as_ref().map_or(&[][..], |reply| &reply.choices);
        let picked = save_it::picks_where(&words, buttons);
        if let Some(what) = save_it::asks_where(picked.as_ref().unwrap_or(&words)) {
            keys::wipe(&mut self.input);
            return self.choose_a_name(what);
        }
        self.said.push(words.clone());
        // An update ends a private chat, and its words don't go into another.
        let kept = (!self.status.private).then(|| words.clone());
        self.send(words.clone(), kept, move |client, progress| match how {
            How::Again => client.run_again(&words, progress),
            How::Pressed => client.press(&words, progress),
            How::Typed => client.say(&words, progress),
        })
    }

    /// What is typed goes along with the pictures above it. They stay there
    /// until it can go.
    fn say_with_pictures(&mut self, words: String) -> Task<Message> {
        if self.busy {
            self.input = words;
            self.not_yet = Some(t!("window.pictures_wait"));
            return Task::none();
        }
        if self.client.is_none() {
            self.input = words;
            return self.find_him();
        }
        if !words.is_empty() {
            self.said.push(words.clone());
        }
        let brought = std::mem::take(&mut self.with_it);
        let paths = brought.iter().map(|one| one.path.clone()).collect();
        // They are in sight all the time, on their way into the chat too.
        let small: Vec<_> = brought
            .iter()
            .filter_map(|one| self.pictures.remove_entry(&one.path))
            .collect();
        let sent = self.send(words.clone(), None, move |client, progress| {
            client.say_with(paths, &words, progress)
        });
        self.brought = brought;
        self.pictures.extend(small);
        sent
    }

    /// Hand over what is in the hidden box. It isn't kept here, not even for
    /// the up arrow, and the chat only shows that there was something.
    fn say_hidden(&mut self) -> Task<Message> {
        if self.input.trim().is_empty() || self.busy {
            return Task::none();
        }
        let secret = Secret::new(std::mem::take(&mut self.input));
        if self.settings.is_some() {
            return self.pick_with(true, move |client| client.secret(secret, &mut |_| {}));
        }
        self.send(
            "••••••••".to_string(),
            None,
            move |client, progress| client.secret(secret, progress),
        )
    }

    /// The service went away before it answered. The window finds it again by
    /// itself. What was asked isn't done once more by itself, because it may
    /// have been done.
    fn is_cut_off(&mut self, again: Option<String>, heard: bool) -> Task<Message> {
        self.busy = false;
        self.client = None;
        self.not_yet = None;
        self.no_more_questions();
        self.now.job = None;
        self.waiting.store(false, Ordering::Relaxed);
        self.doing = None;
        if !heard {
            if let Some(words) = again {
                self.early = Some(words);
                return self.find_him();
            }
        }
        let so_far = std::mem::take(&mut self.streaming);
        let mut reply = Reply::sorry(match (heard, so_far.trim().is_empty()) {
            (false, _) => t!("window.i_was_away").to_string(),
            (true, true) => t!("window.i_was_cut_off").to_string(),
            (true, false) => {
                let so_far = so_far.trim_end();
                t!("window.i_was_cut_off_here", so_far = so_far)
            }
        });
        if let Some(words) = again {
            reply
                .choices
                .push(Choice::new(t!("window.ask_that_once_more"), words));
        }
        self.reply = Some(reply);
        // Typed for later, and it may have leaned on what was cut off.
        self.early = self.then.take();
        self.back_in_the_line();
        Task::batch([self.show_newest(), self.find_him()])
    }

    /// Looks for the service until it is there again.
    fn find_him(&mut self) -> Task<Message> {
        if std::mem::replace(&mut self.finding, true) {
            return Task::none();
        }
        in_background(|send| {
            let found = Client::come_back(&paths::socket_path(), Some(paths::home_dir()));
            send(Message::FoundAgain(match found {
                Ok((client, welcome)) => {
                    Ok((Shared(Arc::new(Mutex::new(client))), Arc::new(welcome)))
                }
                Err(e) if Updated::is(&e) => Err(Gone::Updated),
                Err(_) => Err(Gone::Lost),
            }));
        })
    }

    /// What couldn't be sent goes back to where it was typed.
    fn back_in_the_line(&mut self) {
        if let Some(words) = self.early.take() {
            if self.input.trim().is_empty() {
                self.input = words;
            }
        }
    }

    /// What was let go over TalkOS, once nothing else is going on.
    fn take_what_landed(&mut self) -> Task<Message> {
        let hidden = self.question.is_some() || self.after_a_secret || self.is_secure();
        let landed = self.landed.as_deref().filter(|_| !hidden);
        if let Some(pictures) = landed.and_then(dropped::all_pictures) {
            self.landed = None;
            return self.put_above_the_line(pictures);
        }
        if self.landed.is_some() && self.client.is_none() {
            return self.find_him();
        }
        if self.busy {
            return Task::none();
        }
        let Some(files) = self.landed.take() else {
            return self.take_what_was_asked_elsewhere();
        };
        let shown = dropped::shown(&files);
        let sent = self.send(shown, None, move |client, progress| {
            client.is_here(files, progress)
        });
        self.asked_is_a_file = true;
        sent
    }

    /// One after the other, and none of them is an answer to what he asks
    /// right now. What is half typed here stays as it is.
    fn take_what_was_asked_elsewhere(&mut self) -> Task<Message> {
        let hidden = self.question.is_some() || self.after_a_secret || self.is_secure();
        let asks = self.reply.as_ref().is_some_and(|reply| reply.asks);
        if self.to_do.is_empty() || self.busy || hidden || asks {
            return Task::none();
        }
        if self.client.is_none() {
            return self.find_him();
        }
        let Some(asked) = self.to_do.pop_front() else {
            return Task::none();
        };
        let words = asked.says();
        self.said.push(words.clone());
        let pictures = dropped::all_pictures(&asked.files).unwrap_or_default();
        let shown = match pictures.is_empty() && !asked.files.is_empty() {
            true => [dropped::shown(&asked.files), words.clone()].join("\n"),
            false => words.clone(),
        };
        let typed = std::mem::take(&mut self.input);
        let sent = self.send(shown, None, move |client, progress| {
            match asked.files.is_empty() {
                true => client.say(&words, progress),
                false => client.say_with(asked.files, &words, progress),
            }
        });
        self.input = typed;
        let look = self.look_at_pictures(&pictures);
        self.brought = pictures;
        Task::batch([look, sent])
    }

    /// Small ones above the typing line, side by side, the newest last.
    fn put_above_the_line(&mut self, pictures: Vec<InSight>) -> Task<Message> {
        for one in pictures {
            if !self.with_it.iter().any(|there| there.path == one.path) {
                self.with_it.push(one);
            }
        }
        let more = self.with_it.len() > AT_MOST;
        self.with_it.truncate(AT_MOST);
        self.not_yet = more.then_some(t!("window.four_pictures"));
        let look = self.look_at_pictures(&self.with_it);
        Task::batch([look, self.open_for_an_answer(), operation::focus(INPUT)])
    }

    fn send(
        &mut self,
        shown: String,
        again: Option<String>,
        ask: impl FnOnce(&mut Client, &mut dyn FnMut(Progress)) -> std::io::Result<(Reply, Status)>
            + Send
            + 'static,
    ) -> Task<Message> {
        let Some(Shared(client)) = self.client.clone() else {
            return Task::none();
        };
        let answers_something = self.reply.as_ref().is_some_and(|reply| reply.asks);
        self.make_room_for(shown);
        self.back = 0;
        keys::wipe(&mut self.input);
        self.matches = Matches::default();
        self.picked = None;
        self.streaming.clear();
        self.busy = true;
        the_taco_says("works");
        self.waiting.store(true, Ordering::Relaxed);
        // After a restart nobody remembers what a "yes" was for.
        let again = again.filter(|_| !answers_something);
        let ask = in_background(move |send| {
            let mut client = client.lock().unwrap_or_else(|e| e.into_inner());
            let answer = ask(&mut client, &mut |progress| {
                send(Message::Progress(progress))
            });
            send(match answer {
                Ok((reply, status)) => Message::Answered(Ok((Box::new(reply), status))),
                Err(e) if Updated::is(&e) => Message::Outdated(again),
                Err(e) if PrivateOver::is(&e) => {
                    let reply = Reply::sorry(format!("{PrivateOver}."));
                    Message::Answered(Ok((Box::new(reply), Status::default())))
                }
                Err(e) => Message::CutOff {
                    again,
                    heard: !NeverHeard::is(&e),
                },
            });
        });
        Task::batch([ask, self.show_newest()])
    }

    /// The part of the chat that is drawn. All of it is there, and a button at
    /// its end brings more.
    fn in_the_window(&self) -> &[Exchange] {
        &self.past[self.past.len().saturating_sub(self.shown)..]
    }

    /// Those of a chat that was opened again.
    fn look_at_the_past(&self) -> Task<Message> {
        let all = self.in_the_window().iter();
        let all = all.flat_map(|one| one.pictures.iter().chain(&one.brought));
        self.look_at_pictures(&all.cloned().collect::<Vec<_>>())
    }

    fn look_at_pictures(&self, shown: &[InSight]) -> Task<Message> {
        let new = |one: &&InSight| !self.pictures.contains_key(&one.path);
        let paths: Vec<String> = shown
            .iter()
            .filter(new)
            .map(|one| one.path.clone())
            .collect();
        if paths.is_empty() {
            return Task::none();
        }
        in_background(move |send| {
            for path in paths {
                let small = in_sight::small(&path);
                send(Message::Picture(path, small));
            }
        })
    }

    /// What was asked while something ran stays in the chat, right above it.
    fn keep_the_asides(&mut self) {
        for (asked, reply) in std::mem::take(&mut self.asides) {
            self.number += 1;
            self.past.push(Exchange {
                number: self.number,
                at: self.at,
                asked,
                answer: reply.text,
                details: reply.details,
                all_details: reply.all_details,
                ..Exchange::default()
            });
        }
        self.number += 1;
    }

    /// Something of mine to say while an answer stands there: that one joins
    /// the others, and isn't gone.
    fn say_apart(&mut self, reply: Reply) {
        if self.reply.is_some() {
            self.make_room_for(String::new());
        }
        self.reply = Some(reply);
    }

    /// The newest exchange joins the ones before it, and another begins.
    fn make_room_for(&mut self, asked: String) {
        if let Some(reply) = self.reply.take() {
            let things = Things::of(&reply);
            self.past.push(Exchange {
                number: self.number,
                at: self.at,
                asked: std::mem::take(&mut self.asked),
                answer: reply.text,
                details: reply.details,
                all_details: reply.all_details,
                bash: reply.to_bash,
                file: self.asked_is_a_file,
                brought: std::mem::take(&mut self.brought),
                cloud: match reply.source {
                    Source::Cloud(model) => Some(model),
                    _ => None,
                },
                pictures: reply.pictures,
                credit: reply.credit,
                from_where: reply.from_where,
                choices: things.choices,
                offered: things.offered,
                picked: things.picked,
                read: reply.read,
                changed: things.changed,
            });
            // Small as they are, only those in sight are kept.
            let from = self.past.len().saturating_sub(self.shown);
            let (past, with_it) = (&self.past[from..], &self.with_it);
            self.pictures.retain(|path, _| {
                let shown = past
                    .iter()
                    .flat_map(|one| one.pictures.iter().chain(&one.brought));
                shown.chain(with_it).any(|one| one.path == *path)
            });
        }
        self.number += 1;
        self.at = Some(now());
        self.asked = asked;
        self.asked_is_a_file = false;
    }

    /// Bring back something said before, like a terminal does.
    fn recall(&mut self, step: isize) -> Task<Message> {
        self.back = self.back.saturating_add_signed(step).min(self.said.len());
        self.input = match self.back {
            0 => String::new(),
            n => self.said[self.said.len() - n].clone(),
        };
        operation::move_cursor_to_end(INPUT)
    }

    fn view(&self, id: window::Id) -> Element<'_, Message> {
        if self.menu_window == Some(id) {
            let date = said_at::now().format("%A, %B %-d").to_string();
            return match &self.settings {
                Some(open) => {
                    let asks = self.types_in_the_menu().then(|| self.asks_in_the_menu());
                    let all = stack![
                        open.view(date, asks, self.status.no_x_in_the_menu),
                        self.size_shown()
                    ];
                    aloud::window(t!("window_aloud.menu"), true, all)
                }
                None => space().into(),
            };
        }
        let waits = self.waits_for_someone();
        let mark = if waits {
            // The color for what someone should see now.
            look::cloud()
        } else if self.status.private {
            look::private()
        } else {
            look::accent()
        };
        let ends = self.at_the_ends();
        let mut usual = look::word(t!("window.say_what_you_want"));
        if self.searches {
            usual = t!("window.search_earlier").into();
        }
        if self.status.private {
            // That part is a promise, so it stays.
            let ends = usual.is_empty() || usual.ends_with(['.', '!', '?']);
            usual += if ends { "" } else { "." };
            usual = t!("window.nothing_is_written_down", usual = usual)
                .trim()
                .into();
        }
        let password = self.question.as_ref().and_then(|(question, _)| {
            let what_for = question.what_for.as_ref().filter(|_| question.password)?;
            // Asked again, that comes first, and what for is still below.
            if question.text != t!("answers.your_password") {
                return None;
            }
            Some([question.text.as_str(), ", ", what_for].concat())
        });
        let asks = self.question.as_ref().map(|(question, _)| match question {
            q if q.hidden => password.as_deref().unwrap_or(q.text.trim_end_matches(':')),
            q if !q.choices.is_empty() => t!("window.yes_or_no"),
            _ => t!("window.type_your_answer"),
        });
        let asks = asks.or(self.after_a_secret.then_some("")).or(self.hidden());
        let secure = self.is_secure();
        let height = self.height();
        let slim = height < SLIM;
        let tall = self.is_tall();
        let field: Element<'_, Message> = match secure {
            true => self.hidden_box(asks.unwrap_or_default(), slim),
            false => self.message_box(asks.unwrap_or(&usual), slim),
        };
        // Commands run in another folder than home. Pressing it goes back.
        let folder = self.status.folder.as_deref().map(|folder| {
            button(text(folder.to_string()).size(14))
                .named(t!("window_aloud.folder", folder = folder))
                .on_press_maybe((!self.busy).then(|| Message::Pick("cd ~".into())))
                .padding(Padding::from([2, 6]))
                .style(|_, state| button::Style {
                    text_color: match state {
                        button::Status::Hovered | button::Status::Pressed => look::accent(),
                        _ => look::faint(),
                    },
                    ..button::Style::default()
                })
        });
        let mic = match waits && secure {
            true => Some(mic::lock()),
            false => (!self.status.no_mic_button).then(|| mic::button(Message::Mic)),
        };
        let top = row![text("›").size(26).color(mark)]
            .push(folder)
            .push(field)
            .push(mic)
            .spacing(12)
            .height(if slim { Fill } else { Length::Shrink })
            // With several lines the rest stays beside the last one.
            .align_y(if tall && !slim {
                iced::Alignment::End
            } else {
                iced::Alignment::Center
            });
        // Pasted lines are in the same box, and it grows with them.
        let inside = match slim {
            true => column![top],
            false => column![self.above_the_line(), self.pasted(), top],
        };
        let here = self.focused && self.on_a_button.is_none() && self.settings.is_none();
        let edge = if waits { 2.0 + 3.0 * self.swell() } else { 1.0 };
        let line = container(
            container(inside)
                .padding(Padding::from([0, 14]))
                .width(Fill)
                .height(if slim { Fill } else { Length::Shrink })
                .max_height(if slim { 54.0 } else { f32::INFINITY })
                .style(move |_| container::Style {
                    background: Some(Background::Color(look::field())),
                    border: border::rounded(16).width(edge).color(match here || waits {
                        true => mark,
                        false => look::field_edge(),
                    }),
                    ..container::Style::default()
                }),
        )
        .padding(Padding::from([if slim { 1 } else { 7 }, 0]))
        .height(if slim { Fill } else { Length::Shrink })
        .align_y(iced::Center);
        let page = if slim {
            // What goes on stands at the end of the line.
            let going = self.doing.as_deref().unwrap_or(match self.busy {
                true => "Working",
                false => "",
            });
            let going = text(going).size(12).color(look::faint());
            match height < TIME_ABOVE {
                true => {
                    let [left, right] = ends;
                    column![row![left, line, going]
                        .push(open_now::short(self.open_now()))
                        .push(on_air::short(
                            self.now.on_air.as_ref(),
                            self.status.hides_player
                        ))
                        .push(timers::first(&self.now.timers))
                        .push(row![self.time(), right].align_y(iced::Center))
                        .spacing(16)
                        .align_y(iced::Center)]
                }
                false => column![
                    self.strip(ends),
                    row![line, going].spacing(16).align_y(iced::Center)
                ],
            }
        } else if self.status.newest_at_bottom {
            column![self.strip(ends), self.middle()]
                .push(self.waits_its_turn())
                .push(timers::lines(&self.now.timers))
                .push(on_air::line(
                    self.now.on_air.as_ref(),
                    self.status.hides_player,
                ))
                .push(open_now::line(self.open_now()))
                .push(line)
                .spacing(4)
        } else {
            column![self.strip(ends), line]
                .push(self.waits_its_turn())
                .push(timers::lines(&self.now.timers))
                .push(on_air::line(
                    self.now.on_air.as_ref(),
                    self.status.hides_player,
                ))
                .push(open_now::line(self.now.open_for))
                .push(self.middle())
                .spacing(4)
        }
        .padding(Padding::from([4, 20]));
        let page: Element<'_, Message> = match &self.drawn {
            Some(drawn) => container(self.drawn_view(drawn))
                .padding(Padding::from([4, 12]).bottom(12))
                .into(),
            None => page.into(),
        };
        // Only the lines that changed are drawn again, and letters reach a bit
        // over their edges. With another paper all of it is.
        let mut paper = look::paper();
        if self.turned {
            paper.b += if paper.b > 0.5 { -1.0 } else { 1.0 } / 255.0;
        }
        let page = container(page)
            .width(Fill)
            .height(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(paper)),
                border: border::width(1).color(look::line()),
                ..container::Style::default()
            });
        let mut layers = stack![page, edges(self.side.as_deref())];
        if let Some(at) = self.menu {
            layers = layers.push(self.menu_at(at));
        }
        layers = layers.push(self.size_shown());
        if let Some(files) = &self.over {
            layers = layers.push(held_over(files, slim));
        }
        aloud::window(t!("window_aloud.window"), false, layers)
    }

    /// The program is gone, or goes now, and the talk is back.
    fn close_drawn(&mut self) -> Task<Message> {
        if let Some(drawn) = self.drawn.take().filter(|drawn| drawn.ended.is_none()) {
            let record = drawn.as_a_command(None);
            std::thread::spawn(|| Client::had_the_window(&paths::socket_path(), record));
        }
        DRAWN.store(false, Ordering::Relaxed);
        operation::focus(INPUT)
    }

    /// The program that has the window, with its name and a way to end it.
    fn drawn_view<'a>(&'a self, drawn: &'a drawn::Drawn) -> Element<'a, Message> {
        let ends = self.at_the_ends();
        let says = match drawn.ended {
            Some(Some(code)) => t!("drawn.ended_with", name = drawn.name, code = code),
            Some(None) => t!("drawn.was_ended", name = drawn.name),
            None => drawn.name.clone(),
        };
        let name = text(says).size(14).color(match drawn.ended {
            Some(_) => look::cloud(),
            None => look::faint(),
        });
        let close = button(text(t!("drawn.close")).size(13))
            .padding(Padding::from([4, 12]))
            .on_press(Message::CloseDrawn)
            .style(|_, status| choice_style(false, status));
        let top = row![name, space().width(Fill), close]
            .spacing(12)
            .align_y(iced::Center);
        let sheet = container(drawn.view(Message::DrawnFits))
            .width(Fill)
            .height(Fill)
            .padding(8)
            .style(|_| container::Style {
                background: Some(Background::Color(look::inset())),
                border: border::rounded(10).width(1).color(look::line()),
                ..container::Style::default()
            });
        column![self.strip(ends), top, sheet].spacing(6).into()
    }

    /// What was pressed or dropped and has to wait: it is seen right away.
    fn waits_its_turn(&self) -> Option<Element<'_, Message>> {
        if let Some(words) = &self.then {
            let words = talkos_core::core::text::shorten(words, 80);
            let says = t!("while_it_runs.after_this", words = words);
            return Some(text(says).size(14).color(look::accent()).into());
        }
        let says = match (&self.landed, &self.early, self.not_yet) {
            (Some(files), _, _) => {
                t!("dropped.waits_its_turn", name = dropped::shown(files))
            }
            (_, Some(words), _) => {
                t!(
                    "window.goes_first",
                    words = talkos_core::core::text::shorten(words, 80)
                )
            }
            (_, _, Some(says)) => says.to_string(),
            _ => return None,
        };
        Some(text(says).size(14).color(look::accent()).into())
    }

    /// On top of everything: how big the letters are now, for a moment. While
    /// Ctrl is held it takes the wheel, so that nothing scrolls along.
    fn size_shown(&self) -> Element<'_, Message> {
        let size = self.zoomed.map(|_| {
            container(text(format!("{:.0}%", look::own_size() * 100.0)).size(16))
                .padding(Padding::from([6, 14]))
                .style(|_| container::Style {
                    background: Some(Background::Color(look::inset())),
                    border: border::rounded(10).width(1).color(look::line()),
                    ..container::Style::default()
                })
        });
        let all =
            container(size.map_or_else(|| Element::from(space()), Element::from)).center(Fill);
        match self.ctrl {
            true => mouse_area(all).on_scroll(Message::Wheel).into(),
            false => all.into(),
        }
    }

    /// What the right button offers.
    fn menu_at(&self, at: Point) -> Element<'_, Message> {
        let mut items = column![].width(180);
        let under = self.selection.borrow().under;
        if self.selected().is_some() {
            items = items.push(menu_item(t!("window.copy_selected"), Message::CopySelected));
        } else if let Some(piece) = under.filter(|piece| self.text_of(*piece).is_some()) {
            let what = match piece.1 {
                ASKED => t!("window.copy_what_i_said"),
                ANSWER => t!("window.copy_this_answer"),
                _ => t!("window.copy_this"),
            };
            items = items.push(menu_item(what, Message::Copy(piece)));
        }
        items = items
            .push(menu_item(t!("window.select_all"), Message::SelectAll))
            .push(menu_item(t!("window.paste"), Message::Paste));
        let menu = container(items).padding(4).style(|_| container::Style {
            background: Some(Background::Color(look::inset())),
            border: border::rounded(8).width(1).color(look::line()),
            ..container::Style::default()
        });
        // Kept inside the window.
        let size = self.size.now().unwrap_or(FIRST);
        let x = at.x.min(size.width - 196.0).max(0.0);
        let y = at.y.min(size.height - 120.0).max(0.0);
        let away =
            mouse_area(container(space()).width(Fill).height(Fill)).on_press(Message::NoMenu);
        stack![away, pin(menu).x(x).y(y)].into()
    }

    /// Where passwords and keys go. It shows dots, whatever is typed.
    fn hidden_box<'a>(&'a self, asks: &str, slim: bool) -> Element<'a, Message> {
        let field = text_input(asks, &self.input)
            .secure(true)
            .font(look::font())
            .id(INPUT)
            .on_input(Message::Typed)
            .on_paste(Message::PastedInto)
            .on_submit(Message::Send)
            .size(22)
            .padding(Padding::from([if slim { 2 } else { 10 }, 4]))
            .style(|_, _| text_input::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: border::width(0),
                icon: look::faint(),
                placeholder: look::faint(),
                value: look::ink(),
                selection: Color {
                    a: 0.35,
                    ..look::accent()
                },
            });
        let letters = self.input.chars().count();
        aloud::secret(asks.to_string(), letters, self.on_a_button.is_none(), field)
    }

    /// Where messages are written. It grows with them up to a third of the
    /// window, and then it scrolls.
    fn message_box<'a>(&'a self, asks: &str, slim: bool) -> Element<'a, Message> {
        let (font, size) = match self.in_bash {
            true => (look::code(), 16.0),
            false => (look::font(), 22.0),
        };
        // Always whole lines, and in a slim window that is one.
        let most = if slim {
            29.0
        } else {
            let line = size * 1.3;
            // Something long is what matters right then, more than the talk.
            let part = if self.is_tall() { 0.6 } else { 0.34 };
            (self.height() * part / line).floor().max(2.0) * line + 0.5
        };
        let editor = text_editor(&self.editor)
            .placeholder(asks.to_string())
            .id(INPUT)
            .on_action(Message::Edit)
            .key_binding(keys_in_the_box)
            .font(font)
            .size(size)
            .padding(Padding::from([0, 4]))
            .max_height(most)
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            .style(|_, _| text_editor::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: border::width(0),
                placeholder: look::faint(),
                value: look::ink(),
                selection: Color {
                    a: 0.35,
                    ..look::accent()
                },
            });
        // What scrolled out at the top stays inside of the box.
        let field = container(container(editor).clip(true))
            .padding(Padding::from([if slim { 2 } else { 9 }, 0]));
        let at = self.editor.cursor().position;
        let typed = self.editor.text();
        let line = typed.split('\n').nth(at.line).unwrap_or_default();
        let before = line.get(..at.column).unwrap_or(line).chars().count();
        let here = self.on_a_button.is_none();
        aloud::field(asks.to_string(), typed, (at.line, before), here, field)
    }

    /// Pictures that go along with the next words, each with a way to take it
    /// off again.
    fn above_the_line(&self) -> Option<Element<'_, Message>> {
        if self.with_it.is_empty() {
            return None;
        }
        let each = self
            .with_it
            .iter()
            .map(|one| in_sight::above_the_line(one, &self.pictures));
        Some(
            container(row(each).spacing(10))
                .padding(Padding::ZERO.top(12).bottom(2))
                .into(),
        )
    }

    /// Several lines that were pasted, to look over first.
    fn pasted(&self) -> Element<'_, Message> {
        if self.question.is_some() || self.after_a_secret {
            return space().into();
        }
        if self.is_secret(&self.input) {
            let Some(looks) = keys::how_it_looks(&self.input) else {
                return space().into();
            };
            return container(text(looks).size(12).color(look::faint()))
                .padding(Padding::ZERO.bottom(12))
                .into();
        }
        let Some(block) = &self.block else {
            return space().into();
        };
        // One line of it and how many there are. Pressing it shows them all.
        let first = block.lines().find(|line| !line.trim().is_empty());
        let first = match self.unfolded {
            // It stands right below, with all the others.
            true => String::new(),
            false => first.unwrap_or_default().trim_end().to_string(),
        };
        let count = t!("window.lines_pasted", count = block.lines().count());
        let head = button(
            row![
                text(first)
                    .size(13)
                    .font(look::code())
                    .wrapping(iced::widget::text::Wrapping::None)
                    .width(Fill),
                text(count).size(12).color(look::faint()),
            ]
            .spacing(12)
            .align_y(iced::Center),
        )
        .on_press(Message::Unfold)
        .padding(Padding::from([4, 6]))
        .width(Fill)
        .style(|_, _| button::Style {
            text_color: look::ink(),
            ..button::Style::default()
        });
        let head = row![
            container(head).width(Fill).clip(true),
            quiet("×", t!("window_aloud.drop_the_paste"), Message::DropBlock)
        ]
        .spacing(8)
        .align_y(iced::Center);
        let all = self.unfolded.then(|| {
            let all = text(block.as_str()).size(13).font(look::code());
            container(scrollable(container(all).padding(6).width(Fill)))
                .max_height((self.height() / 3.0).max(80.0))
        });
        let says = match self.block_runs {
            true => t!("window.nothing_runs_until_enter"),
            false => t!("window.enter_sends_it"),
        };
        let says = text(says).size(12).color(look::faint());
        let says = container(says).padding(Padding::from([0, 6]));
        let block = container(column![head].push(all).push(says).spacing(4))
            .padding(8)
            .width(Fill)
            .style(inset);
        container(block)
            .padding(Padding::ZERO.top(10).bottom(4))
            .into()
    }

    /// Matches while something is typed, and otherwise the conversation.
    fn middle(&self) -> Element<'_, Message> {
        if self.shown_matches().is_empty() && !self.searches {
            return self.talk();
        }
        // Right at the line to type in, and what was said stays in sight.
        match self.status.newest_at_bottom {
            true => column![self.talk(), self.offers()],
            false => column![self.offers(), self.talk()],
        }
        .spacing(4)
        .into()
    }

    /// Apps, files and more that fit what is being typed.
    fn offers(&self) -> Element<'_, Message> {
        let (font, size) = match self.searches {
            true => (look::code(), 14.0),
            false => (look::font(), 16.0),
        };
        let rows = self
            .shown_matches()
            .iter()
            .enumerate()
            .map(move |(i, found)| {
                let picked = self.picked == Some(i);
                button(
                    row![
                        text(&found.label).font(font).size(size).width(Fill),
                        text(&found.kind).size(12).color(look::faint()),
                    ]
                    .spacing(12)
                    .align_y(iced::Center),
                )
                .width(Fill)
                .padding(Padding::from([9, 12]))
                .on_press(match self.searches {
                    true => Message::TakeInTheLine(found.say.clone()),
                    false => Message::Say(found.say.clone()),
                })
                .style(move |_, status| {
                    let lit = picked || matches!(status, button::Status::Hovered);
                    button::Style {
                        background: lit.then_some(Background::Color(look::line())),
                        text_color: look::ink(),
                        border: border::rounded(8),
                        ..button::Style::default()
                    }
                })
                .into()
            });
        let hint = match self.picked {
            Some(_) if self.searches => t!("window.enter_runs_it"),
            None if self.searches => t!("window.no_such_command"),
            Some(at) if self.shown_matches().get(at).is_some_and(|m| m.kind == SUM) => {
                t!("window.enter_says_the_sum")
            }
            Some(_) => t!("window.enter_opens_it_down_and_up"),
            None => t!("window.enter_says_it_as_it_is"),
        };
        column![
            column(rows).spacing(2),
            text(hint).size(12).color(look::faint()),
            space().height(12),
        ]
        .spacing(8)
        .into()
    }

    /// Before anything is said: Paco, and a few things to say for whoever
    /// doesn't know where to start.
    fn hello(&self) -> Column<'_, Message> {
        let hello = text(&self.greeting).size(20).color(look::his_ink());
        let mut body = column![self.his_bubble(hello), space().height(6)].spacing(12);
        for idea in &self.suggestions {
            body = body.push(
                button(text(idea).size(15))
                    .padding(Padding::from([7, 14]))
                    .on_press(Message::Say(idea.clone()))
                    .style(|_, status| choice_style(false, status)),
            );
        }
        body
    }

    /// A model that is coming in, whatever else is on the screen.
    fn on_its_way(&self) -> Element<'_, Message> {
        let Some(going) = &self.now.download else {
            return space().into();
        };
        let line = text(&going.text).size(13).color(look::ink());
        if going.over {
            return line.into();
        }
        column![line, bar(going.share.map(one_bar::behind), self.ticks)]
            .spacing(6)
            .into()
    }

    /// The conversation, with its newest end at the line to type in.
    fn talk(&self) -> Element<'_, Message> {
        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        let went_on = self.is_working() || !self.asked.is_empty() || self.reply.is_some();
        let past = match self.past.split_last() {
            // What the hello says is no line of its own yet.
            Some((last, others)) if !went_on && is_the_hello(last, &self.greeting) => others,
            _ => &self.past[..],
        };
        let hidden = past.len().saturating_sub(self.shown);
        if hidden > 0 {
            let count = hidden.min(SHOWN);
            let says = t!("window.show_earlier", count = count);
            let more = small_button(look::word(&says), Message::Earlier);
            parts.push(container(more).center_x(Fill).into());
        }
        for exchange in &past[hidden..] {
            parts.push(self.earlier(exchange));
        }
        let newest = if went_on {
            self.newest()
        } else {
            self.hello().into()
        };
        parts.push(column![newest, self.on_its_way()].spacing(8).into());
        let at_bottom = self.status.newest_at_bottom;
        if !at_bottom {
            parts.reverse();
        }
        let body = column(parts)
            .spacing(34)
            .width(Fill)
            .padding(Padding::ZERO.top(6).bottom(12));
        let bar = scrollable::Scrollbar::new()
            .width(6)
            .scroller_width(6)
            .spacing(10);
        // Held at the newest end, or at the other one while someone reads.
        let end = self.end_is_held();
        let talk = scrollable(body)
            .id(TALK)
            .height(if at_bottom { Shrink } else { Fill })
            .direction(scrollable::Direction::Vertical(bar.anchor(if end {
                scrollable::Anchor::End
            } else {
                scrollable::Anchor::Start
            })))
            .on_scroll(Message::Scrolled);
        let talk = container(talk).height(Fill).align_y(if at_bottom {
            iced::alignment::Vertical::Bottom
        } else {
            iced::alignment::Vertical::Top
        });
        let news = self.news.then(|| {
            let where_to = if at_bottom {
                t!("window.new_answer_below")
            } else {
                t!("window.new_answer_above")
            };
            button(text(where_to).size(13))
                .padding(Padding::from([5, 14]))
                .on_press(Message::ToNewest)
                .style(|_, status| choice_style(true, status))
        });
        match (news, at_bottom) {
            (None, _) => talk.into(),
            (Some(news), true) => column![talk, news].spacing(6).into(),
            (Some(news), false) => column![news, talk].spacing(6).into(),
        }
    }

    /// The newest exchange, with everything that can be pressed.
    fn newest(&self) -> Element<'_, Message> {
        let place = self.place(self.number);
        let mut body = column![].spacing(12).width(Fill);
        let Some(reply) = self.reply.as_ref().filter(|_| self.stays_as_it_is()) else {
            body = body.push(in_sight::beside_their_words(&self.brought, &self.pictures));
            if !self.asked.is_empty() {
                body = body.push(self.bubble(&self.asked, place, false, self.asked_is_a_file));
            }
            body = body.push(self.name(None));
            if let Some((question, _)) = &self.question {
                return self.asking(body, question).into();
            }
            // "Unpacking 54 of 176", which is counted and no line of the output.
            let counted = self
                .now
                .job
                .as_ref()
                .filter(|job| job.share.is_some() && !job.output.contains(&job.text))
                .map(|job| job.text.as_str());
            let line: Element<'_, Message> = match counted.or(self.doing.as_deref()) {
                Some(doing) => text(t!("window.esc_stops_it", doing = doing))
                    .size(17)
                    .color(look::faint())
                    .into(),
                // Another window asked for it, and this one opened later.
                None if self.client.is_none() => text(t!("window.still_busy_with_what_you_asked"))
                    .size(17)
                    .color(look::faint())
                    .into(),
                None if self.streaming.is_empty() => text("…").size(17).color(look::faint()).into(),
                None => {
                    let words = self.piece(&self.streaming, (place, ANSWER)).size(17.0);
                    self.his_bubble(words.color(look::his_ink()).shrunk())
                }
            };
            body = body.push(line);
            if self.streaming.is_empty() {
                let share = self.now.job.as_ref().and_then(|job| job.share);
                body = body.push(bar(share, self.ticks)).push(self.output());
                for (asked, reply) in &self.asides {
                    body = body
                        .push(text(asked).size(14).color(look::faint()))
                        .push(text(&reply.text).size(16).color(look::ink()));
                    if let Some(details) = &reply.details {
                        body = body.push(text(details).size(13).font(look::code()));
                    }
                }
            }
            return body.into();
        };

        let answer = self.answered(&reply.text, &reply.links, place, 17.0);
        // A timer has its buttons on its own line, right above.
        let there = timers::has_these_buttons(&self.now.timers, &reply.choices);
        let buttons = (!reply.choices.is_empty() && !there).then(|| {
            column(reply.choices.iter().enumerate().map(|(i, choice)| {
                let label = format!("{}  {}", i + 1, choice.label);
                let name = format!("{}, {}", i + 1, choice.label);
                let main = reply.asks && !reply.careful && is_a_yes(choice);
                button(text(label).size(14))
                    .named(name)
                    .padding(Padding::from([7, 14]))
                    .on_press(Message::Say(choice.say.clone()))
                    .style(move |_, status| choice_style(main, status))
                    .into()
            }))
            .spacing(6)
        });
        // A question stands right beside its buttons, and so does what it is
        // about, so nobody says yes without having seen it. A list to pick
        // from is a question too.
        let together = reply.asks || reply.choices.len() > 4 || self.status.newest_at_bottom;
        let long = reply
            .details
            .as_ref()
            .is_some_and(|details| details.lines().count() > 8);
        let folds = folds(&reply.pictures, &reply.details, &reply.all_details).then_some(place);
        let details = reply
            .details
            .as_ref()
            .map(|details| self.as_it_is(details, &reply.all_details, (place, DETAILS)))
            .or_else(|| self.put_away(&reply.all_details, (place, DETAILS), folds.is_some()));
        let alone = self.asked.is_empty() && self.brought.is_empty();
        // Beside their words there is only room for the time.
        let whose_alone = match alone {
            true => source(reply),
            false => String::new(),
        };
        body = body.push(in_sight::beside_their_words(&self.brought, &self.pictures));
        if !self.asked.is_empty() {
            body = body.push(self.bubble(&self.asked, place, reply.to_bash, self.asked_is_a_file));
        }
        // Under the mouse it says whose answer it was and how long it took.
        let whose = text(source(reply)).size(12).color(look::faint());
        let whose = container(whose).align_right(Fill).center_y(Fill);
        body = body.push(match alone {
            true => self.name(Some(place)),
            false => hover(container(self.name(Some(place))).width(Fill), whose),
        });
        let place_of_it = self.number;
        let sources = from_where::line(
            &reply.from_where,
            place_of_it,
            self.sources_shown == Some(place_of_it),
        );
        let pictures = in_sight::all(
            &reply.pictures,
            &self.pictures,
            in_sight::Whose::new(reply.credit.as_deref(), folds),
        );
        let changed = what_changed(reply.changed.as_deref());
        if together {
            body = body.push(answer).push(sources).push(pictures).push(changed);
            match details {
                // It stands there once: the first lines, until they want all.
                Some(all) if long && !self.status.newest_at_bottom => {
                    let open = self.all_shown == Some(place);
                    let first: Vec<&str> = reply
                        .details
                        .as_deref()
                        .unwrap_or_default()
                        .lines()
                        .take(4)
                        .collect();
                    let few = container(
                        text(format!("{}\n…", first.join("\n")))
                            .size(13)
                            .font(look::code()),
                    )
                    .padding(12)
                    .width(Fill)
                    .style(inset);
                    let shown: Element<'_, Message> = match open {
                        true => all,
                        false => few.into(),
                    };
                    body = body.push(shown).push(behind(open, place));
                }
                Some(all) => body = body.push(all),
                None => {}
            }
        } else {
            body = body.push(answer).push(sources).push(pictures).push(changed);
            if let Some(buttons) = buttons {
                body = body.push(buttons);
            }
            if let Some(details) = details {
                body = body.push(details);
            }
            let all = self.with_chats_and_source(body, reply);
            let all = all.push(self.read.view(reply.read));
            return self.with_the_time(all, self.at, alone, whose_alone);
        }
        let mut body = if reply.chats.is_empty() {
            body
        } else {
            body.push(self.chats(reply))
        };
        if let Some(buttons) = buttons {
            body = body.push(buttons);
        }
        if let Some(line) = source_line(reply) {
            body = body.push(line);
        }
        body = body.push(self.read.view(reply.read));
        self.with_the_time(body, self.at, alone, whose_alone)
    }

    /// What the running command has printed.
    fn output(&self) -> Element<'_, Message> {
        let job = self.now.job.as_ref();
        // The box and the line under it say that a password is needed, and the
        // bar how far it is.
        let said_already = |line: &str| {
            let share = line.trim().strip_suffix('%');
            share.is_some_and(|share| share.parse::<f32>().is_ok())
                || line.starts_with("[sudo")
                || line.starts_with("Sorry, try again")
                || line.starts_with("sudo: Authentication failed")
        };
        let output = job.map(|job| job.output.lines().filter(|line| !said_already(line)));
        let output = output.map(|lines| lines.collect::<Vec<_>>().join("\n"));
        let Some(output) = output.filter(|output| !output.trim().is_empty()) else {
            return space().into();
        };
        container(text(output).size(13).font(look::code()))
            .padding(12)
            .width(Fill)
            .style(inset)
            .into()
    }

    /// The same in the menu, for something that was picked there.
    fn asks_in_the_menu(&self) -> Element<'_, Message> {
        let all = match (&self.question, self.settings.as_ref()) {
            (Some((question, _)), _) => self.asking(column![].spacing(14), question),
            (None, Some(open)) => {
                let says = open
                    .page
                    .as_deref()
                    .map(|page| text(look::word(&page.text)).size(15));
                column![].spacing(14).push(says)
            }
            _ => column![],
        };
        let hidden = self
            .question
            .as_ref()
            .is_none_or(|(question, _)| question.hidden);
        let name = match &self.question {
            Some((question, _)) => waits_for(question),
            None => String::new(),
        };
        let field = text_input("", &self.input)
            .secure(hidden)
            .font(look::font())
            .id(MENU_LINE)
            .on_input(Message::Typed)
            .on_submit(Message::Send)
            .size(18)
            .padding(Padding::from([8, 12]))
            .style(|_, _| text_input::Style {
                background: Background::Color(look::field()),
                border: border::rounded(10).width(2).color(look::cloud()),
                icon: look::faint(),
                placeholder: look::faint(),
                value: look::ink(),
                selection: look::accent(),
            });
        let letters = self.input.chars().count();
        let field = match hidden {
            true => aloud::secret(name, letters, true, field),
            false => aloud::field(name, self.input.clone(), (0, letters), true, field),
        };
        all.push(field).into()
    }

    /// The command waits, and says for what.
    fn asking<'a>(
        &'a self,
        body: Column<'a, Message>,
        question: &'a Question,
    ) -> Column<'a, Message> {
        let says = waits_for(question);
        let mut buttons = row![].spacing(8);
        for (i, (label, types)) in question.choices.iter().enumerate() {
            buttons = buttons.push(
                button(text(format!("{}  {label}", i + 1)).size(14))
                    .named(format!("{}, {label}", i + 1))
                    .padding(Padding::from([7, 14]))
                    .on_press(Message::Answer(types.clone()))
                    .style(move |_, status| choice_style(i == 0, status)),
            );
        }
        let stop = Message::Key(keyboard::Key::Named(key::Named::Escape));
        buttons = buttons.push(
            button(text(t!("window.stop_it_esc")).size(14))
                .padding(Padding::from([7, 14]))
                .on_press(stop)
                .style(|_, status| choice_style(false, status)),
        );
        body.push(text(says).size(17).color(look::cloud()))
            .push(buttons)
            .push(self.output())
    }

    fn with_chats_and_source<'a>(
        &'a self,
        mut body: Column<'a, Message>,
        reply: &'a Reply,
    ) -> Column<'a, Message> {
        if !reply.chats.is_empty() {
            body = body.push(self.chats(reply));
        }
        match source_line(reply) {
            Some(line) => body.push(line),
            None => body,
        }
    }

    fn chats<'a>(&'a self, reply: &'a Reply) -> Element<'a, Message> {
        column(reply.chats.iter().map(|chat| self.chat_line(chat)))
            .spacing(2)
            .into()
    }

    /// What someone said, on their own side and as easy to read as the
    /// answer.
    fn bubble<'a>(
        &'a self,
        asked: &'a str,
        place: i64,
        bash: bool,
        file: bool,
    ) -> Element<'a, Message> {
        let around = look::has_your_bubble();
        let ink = match around {
            true => look::bubble_ink(),
            false => look::ink(),
        };
        let count = asked.lines().count();
        let folds = count > OPEN_LINES;
        let open = self.all_asked == Some(place);
        let shown = match folds && !open {
            true => first_lines(asked, FOLDED_LINES),
            false => asked,
        };
        let more = folds.then(|| {
            let says = match open {
                true => t!("window.fold").to_string(),
                false => t!("window.show_all_lines", count = count),
            };
            small_button(look::word(&says), Message::AllAsked(place))
        });
        let words = self
            .piece(shown, (place, ASKED))
            .size(16.0)
            .color(ink)
            .shrunk();
        let picture = file.then(|| pictures::draw_at(pictures::SIZE, Which::Paper, ink));
        let words = row![]
            .push(picture)
            .push(words)
            .spacing(8)
            .align_y(iced::Center);
        let words = column![words].push(more).spacing(8);
        let bubble = container(words)
            .padding(Padding::from([8, 14]))
            .style(move |_| container::Style {
                background: around.then(|| Background::Color(look::bubble())),
                border: border::rounded(14),
                ..container::Style::default()
            });
        // Always in sight and right beside it: copy, and for a command run.
        let mut beside = row![].spacing(6);
        if bash {
            let again = Message::RunAgain(asked.to_string());
            beside = beside.push(small_button(look::word(t!("window.run")), again));
        }
        let beside = beside.push(self.copy_button((place, ASKED)));
        let beside = container(beside).padding(Padding::from([7, 0]));
        // Room stays on the other side, for the time and to see whose it is.
        container(row![beside, bubble].spacing(10))
            .width(Fill)
            .align_right(Fill)
            .padding(Padding::ZERO.left(90))
            .into()
    }

    /// Around what Paco said, on his side. Output, pictures and buttons stand
    /// right below, where they have the whole width.
    fn his_bubble<'a>(&self, says: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        let Some(shade) = look::his_bubble() else {
            return says.into();
        };
        let bubble = container(says)
            .padding(Padding::from([10, 16]))
            .style(move |_| container::Style {
                background: Some(Background::Color(shade)),
                border: border::rounded(14),
                ..container::Style::default()
            });
        // Room on the other side, to see whose it is.
        container(bubble)
            .width(Fill)
            .padding(Padding::ZERO.right(60))
            .into()
    }

    /// Ctrl with 0, + or -, which the line gets too.
    fn is_a_size_key(&self, typed: &str) -> bool {
        let count = |text: &str| text.chars().filter(|c| "0+=-".contains(*c)).count();
        CTRL.load(Ordering::Relaxed)
            && typed.len() == self.input.len() + 1
            && count(typed) == count(&self.input) + 1
    }

    /// Whose words follow, and a way to take them along.
    fn name(&self, answered: Option<i64>) -> Element<'_, Message> {
        let color = match self.status.private {
            true => look::private(),
            false => look::accent(),
        };
        let name = text(look::word(t!("menu.paco"))).size(13).color(color);
        let copy = answered.map(|place| self.copy_button((place, ANSWER)));
        row![name]
            .push(copy)
            .spacing(10)
            .align_y(iced::Center)
            .into()
    }

    /// The small things about an exchange show up under the mouse.
    fn with_the_time<'a>(
        &'a self,
        all: impl Into<Element<'a, Message>>,
        at: Option<i64>,
        alone: bool,
        source: String,
    ) -> Element<'a, Message> {
        let when = at.map(|at| self.when(at)).unwrap_or_default();
        let small = row![
            text(when).size(12).color(look::faint()),
            text(source).size(12).color(look::faint()),
        ]
        .spacing(14);
        let small = container(small).padding(Padding::from([9, 0]));
        // Beside the bubble. Without one, on the other side of the name.
        let small = match alone {
            true => small.width(Fill).align_right(Fill).padding(0),
            false => small.width(Fill),
        };
        hover(all, small)
    }

    fn when(&self, at: i64) -> String {
        said_at::beside(at, said_at::now(), self.status.counts_to_24)
    }

    fn copy_button(&self, piece: Piece) -> Element<'_, Message> {
        if self.copied == Some(piece) {
            return container(text(t!("window.copied")).size(12).color(look::accent()))
                .padding(Padding::from([4, 6]))
                .into();
        }
        small_button(look::word(t!("window.copy")), Message::Copy(piece))
    }

    fn piece<'a>(&self, text: &'a str, piece: Piece) -> Words<'a> {
        words(text, piece, &self.selection).color(look::ink())
    }

    /// What Paco said. Code in it has its own box, to copy and to run.
    fn answered<'a>(
        &'a self,
        answer: &'a str,
        links: &[Link],
        place: i64,
        size: f32,
    ) -> Element<'a, Message> {
        let mut all = column![].spacing(10);
        let parts = fences::parts(answer);
        for (piece, part) in (ANSWER..DETAILS).zip(&parts) {
            let piece = (place, piece);
            all = all.push(match part.code {
                false => {
                    let words = self.piece(part.text, piece).size(size).links(links);
                    Element::from(words.color(look::his_ink()).shrunk())
                }
                true => {
                    let words = self.piece(part.text, piece).size(14.0).font(look::code());
                    let run = part.runs.then(|| {
                        let what = Message::RunAgain(fences::commands(part.text));
                        small_button(look::word(t!("window.run")), what)
                    });
                    // To read it once more, change it, and press Enter there.
                    let one_line = part.runs && !part.text.trim().contains('\n');
                    let there = one_line.then(|| {
                        let code = fences::commands(part.text);
                        let code = code.trim_start_matches("$ ");
                        let say = format!("open the terminal with `{code}` typed in");
                        small_button(look::word(t!("window.to_the_terminal")), Message::Say(say))
                    });
                    let copy = self.copy_button(piece);
                    let beside = row![].push(run).push(there).push(copy).spacing(6);
                    let code = container(words.shrunk()).padding(12).style(inset);
                    row![code, beside].spacing(10).align_y(iced::Center).into()
                }
            });
        }
        match answer.trim().is_empty() {
            true => all.into(),
            false => self.his_bubble(all),
        }
    }

    /// An exchange from before: readable, without its buttons.
    fn earlier<'a>(&'a self, exchange: &'a Exchange) -> Element<'a, Message> {
        let place = self.place(exchange.number);
        // Something he said by himself has no question above it.
        let alone = exchange.asked.is_empty() && exchange.brought.is_empty();
        let mut body = column![].spacing(6).width(Fill);
        body = body.push(in_sight::beside_their_words(
            &exchange.brought,
            &self.pictures,
        ));
        if !exchange.asked.is_empty() {
            body = body.push(self.bubble(&exchange.asked, place, exchange.bash, exchange.file));
        }
        body = body.push(self.name(Some(place))).push(self.answered(
            &exchange.answer,
            &[],
            place,
            16.0,
        ));
        let open = self.sources_shown == Some(exchange.number);
        body = body.push(from_where::line(
            &exchange.from_where,
            exchange.number,
            open,
        ));
        let all = &exchange.all_details;
        let folds = folds(&exchange.pictures, &exchange.details, all).then_some(place);
        let whose = in_sight::Whose::new(exchange.credit.as_deref(), folds);
        let below = match in_sight::all(&exchange.pictures, &self.pictures, whose) {
            Some(pictures) => Some(pictures),
            None => whose.line(),
        };
        body = body.push(below);
        body = body.push(what_changed(exchange.changed.as_deref()));
        body = body.push(match &exchange.details {
            Some(details) => Some(self.as_it_is(details, all, (place, DETAILS))),
            None => self.put_away(all, (place, DETAILS), folds.is_some()),
        });
        // Without numbers: those are for the newest answer.
        let gone = |one: &InSight| matches!(self.pictures.get(&one.path), Some(None));
        let there = !exchange.pictures.iter().any(gone);
        if there && !exchange.choices.is_empty() {
            let each = exchange.choices.iter().map(|choice| {
                let say = Message::Say(choice.say.clone());
                small_button(look::word(&choice.label), say)
            });
            body = body.push(row(each).spacing(8).wrap());
        }
        body = body.push(self.what_was_offered(exchange));
        let cloud = exchange.cloud.clone().map(|model| {
            let says = Source::Cloud(model).label();
            text(says).size(12).color(look::cloud())
        });
        let body = body.push(cloud).push(self.read.view(exchange.read));
        self.with_the_time(body, exchange.at, alone, String::new())
    }

    /// The buttons of an answer that is over, as a quiet line: the one that
    /// was taken, or all of them when it went on with something else.
    fn what_was_offered<'a>(&self, exchange: &'a Exchange) -> Option<Element<'a, Message>> {
        let says = match &exchange.picked {
            Some(picked) => t!("window.picked", label = picked),
            None if exchange.offered.is_empty() => return None,
            None => {
                let all = exchange.offered.join(" · ");
                t!("window.offered", all = all)
            }
        };
        Some(text(says).size(12).color(look::faint()).into())
    }

    /// Commands and their output.
    fn as_it_is<'a>(
        &'a self,
        details: &'a str,
        all: &'a Option<String>,
        piece: Piece,
    ) -> Element<'a, Message> {
        let shown = self.the_lines(details, all, piece.0);
        let words = self.piece(shown, piece).size(13.0).font(look::code());
        // "[20 lines above]" opens right where it stands, and folds again.
        let more = above(details).filter(|_| all.is_some()).map(|(count, _)| {
            let says = match self.all_shown == Some(piece.0) {
                true => t!("window.fold").to_string(),
                false => t!("window.lines_above", count = count),
            };
            small_button(look::word(&says), Message::ShowAll(piece.0))
        });
        let words = column![].push(more).push(words).spacing(8).width(Fill);
        container(row![words, self.copy_button(piece)].spacing(12))
            .padding(12)
            .width(Fill)
            .style(inset)
            .into()
    }

    /// Commands that nobody has to read, behind a button.
    fn put_away<'a>(
        &'a self,
        all: &'a Option<String>,
        piece: Piece,
        has_its_own_button: bool,
    ) -> Option<Element<'a, Message>> {
        let all = all.as_deref()?;
        let open = self.all_shown == Some(piece.0);
        let words = open.then(|| {
            let words = self.piece(all, piece).size(13.0).font(look::code());
            container(row![words, self.copy_button(piece)].spacing(12))
                .padding(12)
                .width(Fill)
                .style(inset)
        });
        if has_its_own_button {
            return words.map(Into::into);
        }
        Some(column![behind(open, piece.0), words].spacing(8).into())
    }

    /// One chat in the list: a press opens it, and another one deletes it.
    fn chat_line<'a>(&'a self, chat: &'a ChatLine) -> Element<'a, Message> {
        let when = match (chat.open, chat.at) {
            (true, _) => "this one".to_string(),
            (false, Some(at)) => self.when(at),
            (false, None) => chat.when.clone(),
        };
        let title = row![
            text(&chat.title).size(15).width(Fill),
            text(when).size(12).color(look::faint()),
        ]
        .spacing(12)
        .align_y(iced::Center);
        let plain = |hovered: Option<Color>| {
            move |_: &Theme, status: button::Status| {
                let lit = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: lit.then_some(Background::Color(look::line())),
                    text_color: hovered.filter(|_| lit).unwrap_or(look::ink()),
                    border: border::rounded(8),
                    ..button::Style::default()
                }
            }
        };
        let say = if chat.open {
            "show our chat".to_string()
        } else {
            format!("open chat {}", chat.id)
        };
        row![
            button(title)
                .width(Fill)
                .padding(Padding::from([8, 12]))
                .on_press(Message::Say(say))
                .style(plain(None)),
            button(text(t!("window.delete")).size(12))
                .named(t!("window_aloud.delete_chat", title = chat.title))
                .padding(Padding::from([9, 12]))
                .on_press(Message::Say(format!("delete chat {}", chat.id)))
                .style(plain(Some(look::cloud()))),
        ]
        .align_y(iced::Center)
        .into()
    }
}

/// What a command waits for, in a sentence.
fn waits_for(question: &Question) -> String {
    if question.password && question.text != t!("answers.your_password") {
        [question.text.trim_end_matches(':'), "."].concat()
    } else if question.password {
        match &question.what_for {
            Some(what_for) => t!("window.waiting_for_your_password_for", what_for = what_for),
            None => t!("window.waiting_for_your_password").to_string(),
        }
    } else if question.hidden {
        t!("window.im_waiting_for_you_type_it", text = question.text)
    } else {
        t!("window.im_waiting_for_your_answer", text = question.text)
    }
}

/// A word to press, at the top.
fn menu_item(label: &str, message: Message) -> Element<'_, Message> {
    button(text(label).size(14))
        .width(Fill)
        .padding(Padding::from([7, 12]))
        .on_press(message)
        .style(|_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then_some(Background::Color(look::line())),
            text_color: look::ink(),
            border: border::rounded(6),
            ..button::Style::default()
        })
        .into()
}

/// A word to press that stays in the background.
fn quiet<'a>(label: &'a str, name: &str, message: Message) -> Element<'a, Message> {
    button(text(label).size(12))
        .named(name)
        .padding(0)
        .on_press(message)
        .style(|_, status| button::Style {
            background: None,
            text_color: match status {
                button::Status::Hovered | button::Status::Pressed => look::ink(),
                _ => look::faint(),
            },
            ..button::Style::default()
        })
        .into()
}

/// Small, and still plain to see what it is. Without a word on it, it's gone.
/// Opens and folds what a question would run.
fn behind(open: bool, place: i64) -> Element<'static, Message> {
    let says = match open {
        true => t!("window.fold"),
        false => t!("window.show_more"),
    };
    small_button(look::word(says).to_string(), Message::ShowAll(place))
}

fn small_button(label: String, message: Message) -> Element<'static, Message> {
    if label.is_empty() {
        return space().into();
    }
    button(text(label).size(12))
        .padding(Padding::from([3, 9]))
        .on_press(message)
        .style(|_, status| choice_style(false, status))
        .into()
}

/// Thin borders to pull at, above everything else. What is between them lets
/// presses through.
fn edges(side: Option<&str>) -> Element<'static, Message> {
    use mouse::Interaction::{
        ResizingDiagonallyDown, ResizingDiagonallyUp, ResizingHorizontally, ResizingVertically,
    };
    use window::Direction::{East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West};
    let edge = |width: Length, height: Length, direction, pointer| {
        mouse_area(container(space()).width(width).height(height))
            .on_press(Message::Pull(direction))
            .interaction(pointer)
    };
    let thin = Length::Fixed(EDGE);
    // A short line in the middle shows where to pull.
    let grip = |direction| {
        let mark = container(space())
            .width(44)
            .height(3)
            .style(|_| container::Style {
                background: Some(Background::Color(look::faint())),
                border: border::rounded(2),
                ..container::Style::default()
            });
        mouse_area(container(mark).center(Fill).height(GRIP))
            .on_press(Message::Pull(direction))
            .interaction(ResizingVertically)
    };
    let north = match side {
        Some("bottom") => grip(North),
        _ => edge(Fill, thin, North, ResizingVertically),
    };
    let south = match side {
        Some("top") => grip(South),
        _ => edge(Fill, thin, South, ResizingVertically),
    };
    column![
        row![
            edge(thin, thin, NorthWest, ResizingDiagonallyDown),
            north,
            edge(thin, thin, NorthEast, ResizingDiagonallyUp),
        ],
        row![
            edge(thin, Fill, West, ResizingHorizontally),
            space().width(Fill),
            edge(thin, Fill, East, ResizingHorizontally),
        ]
        .height(Fill),
        row![
            edge(thin, thin, SouthWest, ResizingDiagonallyUp),
            south,
            edge(thin, thin, SouthEast, ResizingDiagonallyDown),
        ],
    ]
    .into()
}

/// Who answered, how fast, and from what.
fn source(reply: &Reply) -> String {
    let took = match reply.took_ms {
        ms if ms < 1000 => t!("window.ms", ms = ms),
        ms if ms < 120_000 => format!("{:.1} s", ms as f64 / 1000.0),
        ms => t!("window.min", min = ms / 60_000),
    };
    let line = format!("{} · {took}", reply.source.label());
    match reply.evidence.is_empty() {
        true => line,
        false => {
            let from: Vec<&str> = reply.evidence.iter().map(|one| name_of(one)).collect();
            format!("from {} · {line}", from.join(", "))
        }
    }
}

/// A file by its name. The whole path shows with the mouse on it.
fn name_of(from: &str) -> &str {
    match from.starts_with(['/', '~']) {
        true => from.rsplit('/').next().unwrap_or(from),
        false => from,
    }
}

/// What has to be in sight without a mouse on it: that the cloud answered, or
/// what ran instead of what was typed.
fn always_seen(reply: &Reply) -> Option<String> {
    match (&reply.ran, &reply.source) {
        (Some(ran), _) => Some(format!("ran {ran} · {}", source(reply))),
        (None, Source::Cloud(_)) => Some(source(reply)),
        _ => None,
    }
}

/// Our own line on what changed, between his answer and the buttons that take
/// it back. None when nothing did.
fn what_changed(line: Option<&str>) -> Option<Element<'_, Message>> {
    line.map(|line| text(line).size(14).into())
}

fn source_line(reply: &Reply) -> Option<Element<'_, Message>> {
    // Beside a picture it stands right there.
    let credit = reply
        .credit
        .as_deref()
        .filter(|_| reply.pictures.is_empty());
    let credit = credit.map(|from| text(from).size(12).color(look::faint()));
    let who = who_line(reply);
    (credit.is_some() || who.is_some()).then(|| column![credit, who].spacing(4).into())
}

fn who_line(reply: &Reply) -> Option<Element<'_, Message>> {
    let color = match reply.source {
        Source::Cloud(_) => look::cloud(),
        _ => look::faint(),
    };
    let line = text(always_seen(reply)?).size(12).color(color);
    let paths = reply.evidence.iter().filter(|one| name_of(one) != *one);
    let paths: Vec<&str> = paths.map(String::as_str).collect();
    if paths.is_empty() {
        return Some(line.into());
    }
    let paths = container(text(paths.join("\n")).size(12))
        .padding([4, 8])
        .style(inset);
    Some(tooltip(line, paths, tooltip::Position::Top).into())
}

fn inset(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(look::inset())),
        border: border::rounded(8),
        ..container::Style::default()
    }
}

/// How he got to an answer stands behind its button from the start.
fn put_behind(mut reply: Reply) -> Reply {
    if reply.folded {
        let shown = reply.details.take();
        reply.all_details = reply.all_details.or(shown);
    }
    reply
}

/// Whether what there is to know about a picture stands behind the line that
/// says whose it is.
fn folds(pictures: &[InSight], details: &Option<String>, all: &Option<String>) -> bool {
    !pictures.is_empty() && details.is_none() && all.is_some()
}

/// The first so many lines, as they stand.
fn first_lines(text: &str, count: usize) -> &str {
    let end = text.match_indices('\n').nth(count.saturating_sub(1));
    end.map_or(text, |(at, _)| &text[..at])
}

/// "[20 lines above]", and what stands below it.
fn above(details: &str) -> Option<(usize, &str)> {
    let (count, rest) = details.strip_prefix('[')?.split_once(" lines above]\n")?;
    Some((count.parse().ok()?, rest))
}

/// The commands in what an answer shows, without the sign in front of them.
/// The pieces of an answer, in the order they are read.
fn in_parts(place: i64, answer: &str) -> impl Iterator<Item = (Piece, &str)> {
    let parts = fences::parts(answer).into_iter().map(|part| part.text);
    (ANSWER..DETAILS)
        .map(move |piece| (place, piece))
        .zip(parts)
}

fn only_commands(details: &str) -> Option<String> {
    let lines: Vec<&str> = details
        .lines()
        .filter_map(|line| line.strip_prefix("$ "))
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn now() -> i64 {
    said_at::now().timestamp()
}

/// So that "9:06" becomes "9:06 AM" while the window stays open.
fn minutes() -> impl iced::futures::Stream<Item = Message> {
    let (sender, receiver) = mpsc::unbounded();
    std::thread::spawn(move || loop {
        // The time on top changes when the minute does.
        let into = u64::try_from(now().rem_euclid(60)).unwrap_or(0);
        std::thread::sleep(Duration::from_millis((60 - into) * 1000 + 50));
        if sender.unbounded_send(Message::Older).is_err() {
            return;
        }
    });
    receiver
}

fn many_moments() -> impl iced::futures::Stream<Item = Message> {
    let (sender, receiver) = mpsc::unbounded();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(40));
        if sender.unbounded_send(Message::Swell).is_err() {
            return;
        }
    });
    receiver
}

/// How long the last look at everything in the menu took, in milliseconds.
static LOOK_TOOK: AtomicU64 = AtomicU64::new(0);

/// Until the next look. A computer that is slow or busy is asked less often,
/// so that this never takes more than a small part of it.
fn rests(took: u64) -> Duration {
    Duration::from_millis(took.saturating_mul(20).clamp(2_000, 60_000))
}

fn now_and_then() -> impl iced::futures::Stream<Item = Message> {
    let (sender, receiver) = mpsc::unbounded();
    std::thread::spawn(move || loop {
        std::thread::sleep(rests(LOOK_TOOK.load(Ordering::Relaxed)));
        if sender.unbounded_send(Message::LookAgain).is_err() {
            return;
        }
    });
    receiver
}

/// How far something is, or that it goes on when nobody knows how far.
fn bar(share: Option<f32>, ticks: usize) -> Element<'static, Message> {
    const PARTS: u16 = 1000;
    let part = |portion: u16, color: Color| {
        container(space().height(6))
            .width(Length::FillPortion(portion.max(1)))
            .style(move |_| container::Style {
                background: Some(Background::Color(color)),
                border: border::rounded(3),
                ..container::Style::default()
            })
    };
    let bar = match share {
        Some(share) => {
            let done = (share.clamp(0.0, 1.0) * f32::from(PARTS)) as u16;
            row![part(done, look::accent()), part(PARTS - done, look::line())]
        }
        None => {
            // A short piece that goes back and forth.
            const PIECE: u16 = 220;
            let way = usize::from(PARTS - PIECE);
            let at = ticks * 45 % (2 * way);
            let at = at.min(2 * way - at) as u16;
            row![
                part(at, look::line()),
                part(PIECE, look::accent()),
                part(PARTS - PIECE - at, look::line())
            ]
        }
    };
    bar.width(Fill).into()
}

/// Ask how far things are while someone waits or a model is on its way. Does
/// nothing the rest of the time.
fn watch(waiting: &AtomicBool, send: &dyn Fn(Message)) {
    let mut client = None;
    let mut now = Now::default();
    let mut round = 0usize;
    loop {
        std::thread::sleep(Duration::from_millis(120));
        round = round.wrapping_add(1);
        let someone_waits = waiting.load(Ordering::Relaxed);
        let is_coming = |now: &Now| now.download.as_ref().is_some_and(|d| !d.over);
        let coming = is_coming(&now);
        // Four times a second, or every two seconds when nothing goes on.
        let every = match (someone_waits || coming, now.timers.is_empty()) {
            (true, _) => 2,
            (_, false) => 4,
            (_, true) => 16,
        };
        if round.is_multiple_of(every) {
            if client.is_none() {
                client = Client::for_typing(&paths::socket_path()).ok();
            }
            let newer = match client.as_mut().map(Client::going) {
                Some(Ok(newer)) => newer,
                // Without a service this window does the work itself.
                _ => {
                    client = None;
                    Now::here()
                }
            };
            // How the last download ended is only news once.
            let news = (coming || is_coming(&newer)) && newer.download != now.download
                || newer.question != now.question
                || !newer.timers.is_empty()
                || newer.timers != now.timers
                || newer.on_air != now.on_air
                || newer.beside != now.beside
                || newer.open_for.map(left) != now.open_for.map(left);
            now = newer;
            if news && !someone_waits {
                send(Message::Tick(Box::new(now.clone())));
            }
        }
        if someone_waits || is_coming(&now) {
            let mut shown = now.clone();
            shown.download = shown.download.filter(|d| !d.over);
            send(Message::Tick(Box::new(shown)));
        }
    }
}

/// The desktop lets no window come forward by itself, so the extension helps.
fn to_front() {
    place("front");
}

fn place(how: &str) {
    is_placed(how);
}

/// A mark on it for whoever is on another desktop. One after the other, and
/// only the newest of them.
fn the_taco_says(how: &'static str) {
    static TELLS: std::sync::OnceLock<std::sync::mpsc::Sender<&'static str>> =
        std::sync::OnceLock::new();
    let tells = TELLS.get_or_init(|| {
        let (tells, hears) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(how) = hears.recv() {
                let newest = hears.try_iter().last().unwrap_or(how);
                if windows::extension_runs() {
                    place(&["taco-", newest].concat());
                }
            }
        });
        tells
    });
    let _ = tells.send(how);
}

/// Whether it was done.
fn is_placed(how: &str) -> bool {
    let done = std::process::Command::new("sh")
        .args(["-c", &windows::place_command(how)])
        .output();
    done.is_ok_and(|done| done.stdout.starts_with(b"(true"))
}

/// What the desktop has around this window right now.
#[derive(Debug, Clone, Default, PartialEq)]
struct Around {
    /// The end of the top row where the desktop has its arrow, if it has one.
    arrow_at_the_right: Option<bool>,
    /// The desktops beside his own, from left to right. Two empty names
    /// without one.
    beside_him: [String; 2],
    /// The bar at the top is on every desktop. It has the time and the ways to
    /// the other ones, so there is no row like it in here.
    one_bar: bool,
    /// He has a desktop to himself, and is no window among others.
    has_his_own: bool,
    /// The left button of the mouse opens the calendar on a time, and the
    /// right one the settings. Or the other way round.
    time_opens_calendar: bool,
}

impl Around {
    fn now(fills: bool) -> Self {
        if !windows::extension_runs() {
            return Self::default();
        }
        let out = std::process::Command::new("gsettings")
            .args(["list-recursively", "org.talkos.desktop"])
            .output();
        let out = out.ok().filter(|out| out.status.success());
        let all = out.map(|out| String::from_utf8_lossy(&out.stdout).into_owned());
        Self::read(&all.unwrap_or_default(), fills)
    }

    fn read(all: &str, fills: bool) -> Self {
        let says = |key: &str| {
            all.lines().find_map(|line| {
                let (name, value) = line.strip_prefix("org.talkos.desktop ")?.split_once(' ')?;
                (name == key).then_some(value)
            })
        };
        Self {
            arrow_at_the_right: (fills && says("desktop-arrow") == Some("true"))
                .then(|| says("desktop-arrow-side") != Some("'left'")),
            beside_him: two_names(says("beside-him").unwrap_or_default()),
            one_bar: says("one-bar") == Some("true"),
            has_his_own: says("own-desktop") == Some("'own'"),
            time_opens_calendar: says("time-opens") == Some("'calendar'"),
        }
    }
}

/// The bar at the top wears what this window wears.
fn dress_the_bar() -> Task<Message> {
    let hex = |color: Color| {
        let [red, green, blue, _] = color.into_rgba8();
        format!("'#{red:02x}{green:02x}{blue:02x}'")
    };
    let of_the_time = [
        TimePart::Hours,
        TimePart::Colon,
        TimePart::Minutes,
        TimePart::Half,
    ];
    let mut colors = vec![hex(look::paper()), hex(look::ink())];
    colors.extend(of_the_time.map(|part| match look::time_part(part, false) {
        Some(color) => hex(color),
        None => hex(look::clock()),
    }));
    let colors = format!("[{}]", colors.join(", "));
    in_background(move |_| {
        if windows::extension_runs() {
            let _ = std::process::Command::new("gsettings")
                .args(["set", "org.talkos.desktop", "bar-look", &colors])
                .status();
        }
    })
}

/// The usual window that asks for a file or a folder.
fn chosen_with(how: Vec<String>) -> Option<String> {
    let chosen = std::process::Command::new("zenity")
        .args(how)
        .current_dir(paths::home_dir())
        .output();
    let chosen = chosen.ok().filter(|out| out.status.success())?;
    let place = String::from_utf8_lossy(&chosen.stdout).trim().to_string();
    (!place.is_empty()).then_some(place)
}

/// "8:41 PM" as its hours, the colon, its minutes, and which half of the day.
fn in_pieces(time: &str) -> [(TimePart, String); 4] {
    let (hours, rest) = time.split_once(':').unwrap_or((time, ""));
    let end = rest.find(' ').unwrap_or(rest.len());
    let (minutes, half) = rest.split_at(end);
    [
        (TimePart::Hours, hours.to_string()),
        (TimePart::Colon, ":".to_string()),
        (TimePart::Minutes, minutes.to_string()),
        (TimePart::Half, half.to_string()),
    ]
}

/// `['Web', "Bob's"]` as gsettings writes it.
fn two_names(list: &str) -> [String; 2] {
    let mut names = Vec::new();
    let mut letters = list.chars();
    while let Some(quote) = letters.find(|c| ['\'', '"'].contains(c)) {
        let mut name = String::new();
        while let Some(c) = letters.next().filter(|c| *c != quote) {
            name.push(if c == '\\' {
                letters.next().unwrap_or(c)
            } else {
                c
            });
        }
        names.push(name);
    }
    let mut names = names.into_iter();
    [
        names.next().unwrap_or_default(),
        names.next().unwrap_or_default(),
    ]
}

/// How much room an arrow with this name takes. The small menus of the
/// pictures beside it hang where they stand, so that has to be known.
fn to_a_side(name: &str) -> f32 {
    match name.chars().count().min(16) {
        0 => 0.0,
        letters => 46.0 + letters as f32 * 8.0,
    }
}

fn to_the_clipboard(text: String) -> Task<Message> {
    // A number alone goes along as a calculator or a table reads it.
    let text = Marks::here().plain(&text).unwrap_or(text);
    // Also as what was selected last. A virtual machine that shares its
    // clipboard, like VMware's, passes that on when it can't tell which of the
    // two is newer.
    Task::batch([
        clipboard::write(text.clone()),
        clipboard::write_primary(text),
    ])
}

/// Someone who switched moving things off doesn't want one here either.
fn ask_whether_to_keep_still() -> Task<Message> {
    in_background(|send| {
        let moves = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .output();
        let still = moves.is_ok_and(|out| out.stdout.starts_with(b"false"));
        send(Message::Still(still));
    })
}

/// Where the window belongs is up to the extension. Without it, nowhere.
fn ask_for_the_side() -> Task<Message> {
    in_background(|send| {
        let side = windows::extension_runs()
            .then(|| {
                std::process::Command::new("gsettings")
                    .args(["get", "org.talkos.desktop", "window-place"])
                    .output()
            })
            .and_then(Result::ok)
            .map(|out| {
                String::from_utf8_lossy(&out.stdout)
                    .trim()
                    .replace('\'', "")
            })
            .filter(|side| ["top", "bottom", "left", "right", "whole"].contains(&side.as_str()));
        send(Message::Placed(side));
        // What was changed elsewhere, or by what was just asked for.
        send(Message::Desktop(look::of_the_desktop()));
    })
}

fn point_out() {
    let words = t!("window.something_asks_you_a_question_press");
    let _ = std::process::Command::new("sh")
        .args(["-c", &notification(words, false)])
        .output();
}

fn choice_style(main: bool, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let (background, ink, line) = match (main, hovered) {
        (true, false) => (look::accent(), look::on_accent(), look::accent()),
        (true, true) => (look::accent_lit(), look::on_accent(), look::accent()),
        (false, false) => (look::paper(), look::ink(), look::edge()),
        (false, true) => (look::line(), look::ink(), look::edge()),
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: ink,
        border: border::rounded(8).width(1).color(line),
        shadow: Shadow::default(),
        ..button::Style::default()
    }
}

/// Run something slow on its own thread, turning what it sends into messages.
fn in_background(work: impl FnOnce(&dyn Fn(Message)) + Send + 'static) -> Task<Message> {
    let (sender, receiver) = mpsc::unbounded();
    std::thread::spawn(move || {
        work(&|message| {
            // Nobody is listening once the window has closed.
            let _ = sender.unbounded_send(message);
        });
    });
    Task::stream(receiver)
}

#[cfg(test)]
mod tests {
    use super::*;
    use talkos_core::core::assistant::own_keys::KEYS;

    fn busy_with(words: &str) -> App {
        App {
            busy: true,
            streaming: "The moon is".into(),
            input: "and then".into(),
            said: vec![words.to_string()],
            ..App::default()
        }
    }

    /// The page that an answer is from opens beside it. The answer stays.
    #[test]
    fn a_press_beside_the_talk_leaves_the_answer_alone() {
        let mut app = App {
            busy: true,
            picks: true,
            reply: Some(Reply::say("It was in 1908.")),
            streaming: "It was in 1908 [1].".into(),
            ..App::default()
        };
        assert!(app.stays_as_it_is());
        app.picks = false;
        assert!(!app.stays_as_it_is());
    }

    /// Nothing is done once more by itself, and nothing they typed is gone.
    #[test]
    fn a_cut_off_answer_says_so_and_offers_it_again() {
        let mut app = busy_with("tell me about the moon");
        let again = Some("tell me about the moon".to_string());
        let _ = app.is_cut_off(again, true);
        let reply = app.reply.as_ref().unwrap();
        assert!(
            !reply.ok && reply.text.starts_with("The moon is"),
            "{reply:?}"
        );
        assert_eq!(reply.choices[0].say, "tell me about the moon");
        assert!(app.finding && !app.busy && app.early.is_none());
        assert_eq!(app.input, "and then");

        // Typed meanwhile, it stays in the line and goes when he is back.
        app.input = "2 + 2".into();
        let _ = app.say("2 + 2".into());
        assert_eq!(
            (app.input.as_str(), app.early.as_deref()),
            ("2 + 2", Some("2 + 2"))
        );
        // Until they change it: then it isn't what they sent.
        let _ = app.take(Message::Typed("2 + 23".into()));
        assert_eq!(app.early, None);

        let _ = app.take(Message::FoundAgain(Err(Gone::Lost)));
        assert!(!app.finding && !app.reply.as_ref().unwrap().ok);
        assert_eq!(app.input, "2 + 23");
    }

    #[test]
    fn what_never_got_there_is_sent_again() {
        let mut app = busy_with("open my notes");
        let _ = app.is_cut_off(Some("open my notes".into()), false);
        assert_eq!(app.early.as_deref(), Some("open my notes"));
        assert!(app.finding && app.reply.is_none());
        // What was hidden is never kept, so it has to be typed again.
        let mut app = busy_with("");
        let _ = app.is_cut_off(None, false);
        assert!(app.reply.as_ref().unwrap().choices.is_empty() && app.early.is_none());
    }

    #[test]
    fn a_slow_computer_is_asked_less_often() {
        for (took, seconds) in [(0, 2), (80, 2), (500, 10), (9_000, 60)] {
            assert_eq!(rests(took), Duration::from_secs(seconds));
        }
    }

    #[test]
    fn the_settings_of_the_desktop_are_read_in_one_go() {
        let all = "org.talkos.desktop beside-him ['Web', \"Bob's\"]\n\
                   org.talkos.desktop desktop-arrow true\n\
                   org.talkos.desktop desktop-arrow-side 'left'\n\
                   org.talkos.desktop one-bar true\n\
                   org.talkos.desktop time-opens 'calendar'\n\
                   org.talkos.desktop own-desktop 'own'\n";
        let around = Around::read(all, true);
        assert_eq!(around.beside_him, ["Web", "Bob's"]);
        assert_eq!(around.arrow_at_the_right, Some(false));
        assert!(around.one_bar && !Around::read("", true).one_bar);
        // Esc goes by this, also where the bar has the names.
        assert!(around.has_his_own && !Around::read("", true).has_his_own);
        assert!(around.time_opens_calendar && !Around::read("", true).time_opens_calendar);
        assert_eq!(Around::read(all, false).arrow_at_the_right, None);
    }

    /// He can only tell what a key does when it's in his list.
    #[test]
    fn every_key_that_does_something_is_in_the_list() {
        let code = include_str!("main.rs");
        let code = &code[..code.rfind("mod tests {").unwrap()];
        let known = |key: &str| KEYS.iter().any(|(one, _)| *one == key);
        for part in code.split("key::Named::").skip(1) {
            let name: String = part.chars().take_while(|c| c.is_alphanumeric()).collect();
            // Someone who writes rubs out, as everywhere.
            if name == "Backspace" {
                continue;
            }
            let key = match name.as_str() {
                "Enter" => "Return",
                "Space" => "space",
                "PageUp" => "Page_Up",
                "PageDown" => "Page_Down",
                arrow => arrow.trim_start_matches("Arrow"),
            };
            assert!(known(key), "{key} does something and isn't in own_keys.rs");
        }
        let held = "if modifiers.command() => match";
        let held = code.split(held).nth(1).unwrap();
        let held = &held[..held.find("_ => None").unwrap()];
        for key in held.split('"').skip(1).step_by(2) {
            let key = match key {
                "+" | "=" => "plus".to_string(),
                "-" => "minus".to_string(),
                key => key.to_lowercase(),
            };
            assert!(known(&["<Control>", &key].concat()), "Ctrl and {key}");
        }
    }
}
