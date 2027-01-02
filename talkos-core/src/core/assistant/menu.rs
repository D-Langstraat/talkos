//! Everything that can be set, for the menu behind the time.
//!
//! A choice here is a sentence that does the same when it is typed. So the
//! menu and asking are one thing and can't drift apart, and a test says every
//! one of these sentences and looks whether the menu shows it.

use super::clock;
use super::commands::{keep_in_words, See};
use super::drawn_here;
use super::engine::{Assistant, OnProgress, Session};
use super::folder_levels::said_for;
use super::frustrated;
use super::goes_along;
use super::how_they_talk;
use super::old_talk;
use super::permissions;
use super::reads_at_once;
use super::reply::Reply;
use super::thinking;
use super::tools_tab;
use super::update_rows::{Part, There, UPDATES};
use super::your_boxes::Page;
use crate::core::desktop::pieces::{self, Side};
use crate::core::exec::lock;
use crate::core::exec::runner::Outcome;
use crate::core::lang;
use crate::core::settings::{AiMode, BringsUp, Housekeeping, Keep, May, Showing, Thinking, Typos};
use crate::core::stores;
use crate::core::theme::{self, Beside, Clock, Corner, Theme};
use crate::core::ways::Ways;
use crate::t;
use serde::{Deserialize, Serialize};

/// What the menu shows, read at the moment it opens.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Menu {
    /// The computer itself: network, notifications, sound and power, as small
    /// pictures in the corner.
    #[serde(default)]
    pub icons: Vec<Icon>,
    /// The ones that someone put in the bar. They are there and not here, like
    /// an app in the dock isn't in the list of apps.
    #[serde(default)]
    pub in_the_bar: Vec<Icon>,
    /// One of them is in sight at a time.
    #[serde(default)]
    pub tabs: Vec<Tab>,
    /// What F1 opens, in the same kind of menu.
    #[serde(default)]
    pub help: Vec<Tab>,
}

/// A picture that shows how something is, and drops down what can be done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Icon {
    pub picture: Picture,
    /// For the mouse that rests on it.
    pub about: String,
    /// A press does this at once, and nothing drops down.
    #[serde(default)]
    pub press: Option<String>,
    /// Above what drops down: how it is, in a few words.
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub rows: Vec<Row>,
    /// Where it can go, for the right button of the mouse.
    #[serde(default)]
    pub places: Vec<Row>,
}

impl Picture {
    /// Which of the pictures in the corner it is, whatever it shows.
    pub fn corner(self) -> Corner {
        match self {
            Self::Cable | Self::Wireless | Self::Mobile | Self::Offline => Corner::Network,
            Self::Bell | Self::BellOff => Corner::Notifications,
            Self::Sound(_) | Self::SoundOff => Corner::Volume,
            Self::Power => Corner::Power,
        }
    }
}

/// What to press to have it somewhere else than now.
fn places(picture: Picture, look: &Theme) -> Vec<Row> {
    let corner = picture.corner();
    let now = look.beside(corner);
    [Some(Beside::Left), Some(Beside::Right), None]
        .into_iter()
        .filter(|to| *to != now)
        .map(|to| {
            let label = match to {
                Some(Beside::Left) => t!("beside_time.to_the_left"),
                Some(Beside::Right) => t!("beside_time.to_the_right"),
                None => t!("beside_time.only_in_the_menu"),
            };
            deed(label, &super::beside_time::words_for(corner, to))
        })
        .collect()
}

type Look<'a> = &'a dyn Fn(&str) -> Outcome;

/// How those are now that stand beside the time.
pub fn beside_the_time(ask: Look) -> Vec<Icon> {
    let look = Theme::load();
    if look.left_of_time.is_empty() && look.right_of_time.is_empty() {
        return Vec::new();
    }
    // This is asked again and again, so only for what is in sight.
    the_computer(ask, &|corner| look.beside(corner).is_some())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Picture {
    Cable,
    Wireless,
    Mobile,
    /// Nothing is connected, or it leads nowhere.
    Offline,
    Bell,
    BellOff,
    /// How loud, in percent.
    Sound(u8),
    SoundOff,
    Power,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    /// Stays the same in every language.
    pub name: String,
    pub title: String,
    #[serde(default)]
    pub sections: Vec<Section>,
    /// There is nothing under it: a press goes somewhere else.
    #[serde(default)]
    pub leads: Option<String>,
    /// A page behind a line of this tab, which has no name of its own above.
    #[serde(default)]
    pub inside: Option<String>,
    /// Above all of it, in a line of its own.
    #[serde(default)]
    pub note: Option<String>,
    /// Something of this page that can be said just as well.
    #[serde(default)]
    pub example: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub title: String,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub label: String,
    pub kind: Kind,
    pub choices: Vec<Choice>,
    /// How it is now. `None` when that is none of the choices.
    pub now: Option<usize>,
    /// A small button in front of it, like "Mute" for a slider.
    #[serde(default)]
    pub beside: Option<Choice>,
    /// What it means the way it is set now, in a few words under it.
    #[serde(default)]
    pub about: Option<String>,
    /// Beside its name, for something small like since when.
    #[serde(default)]
    pub aside: Option<String>,
    /// For people who want to know more, behind a small "i" beside the name.
    #[serde(default)]
    pub more: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Off is the first choice and on the second.
    Switch,
    /// One of a few.
    Pick,
    /// From little to much.
    Slide,
    /// Leads to a question or a list of its own.
    Link,
    /// One thing to do, and the whole line is its button.
    Deed,
    /// A few things to do beside each other, each with an answer of its own.
    Deeds,
    /// A chat from before: to open, and to delete.
    Chat,
    /// Makes the list of chats above it longer. The window does that by itself
    /// and nothing is said.
    More,
    /// Goes to a page behind this tab, whose name is what is said.
    Opens,
    /// Buttons at the end of a line, each with an answer to show right there.
    Shows,
    /// The same, and each just does it. The page shows what came of it.
    Acts,
    /// Something to say. A press writes it in the line, and nothing runs.
    Try,
    /// Only to read: what it is, and how it is.
    Fact,
    /// A box to tick. It stays in the window: `now` is how it starts, and its
    /// one choice says what is inside and has the word for it.
    Tick,
    /// Does something with all that is ticked. Its words are for one, for more
    /// and for none, and in each the window puts how many and which.
    DoTicked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    /// The same thing in words.
    pub say: String,
}

/// The page with a row for each kind of update.
const EACH: &str = "updates";

/// The page with the folders he reads inside.
const FOLDERS: &str = "folders";

/// How many chats from before are in sight at first, and how many more with each
/// press on "Older chats".
pub const CHATS: usize = 12;

/// Asking for the menu itself, or for one part of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wanted {
    /// One that was named.
    tab: Option<&'static str>,
    /// What else was said, which may be the name of a setting.
    about: Vec<String>,
}

impl Wanted {
    /// The menu as it opens, and no page or setting of it.
    pub(super) fn all_of_it() -> Self {
        Self {
            tab: None,
            about: Vec::new(),
        }
    }
}

/// A phrase for one of his own pages, said while something else is at work.
/// It is looked up where all their phrases are, and nobody has to think.
pub fn opens_meanwhile(text: &str) -> Option<Reply> {
    let ways = Ways::at(&stores::at("memory.db")).ok()?;
    let wanted = understand(&ways.exactly(text)?.meant)?;
    let mut reply = Reply::say(t!("menu.its_behind_the_time"));
    reply.menu = Some(wanted.tab.unwrap_or_default().to_string());
    wanted.about.is_empty().then_some(reply)
}

const TABS: &[(&str, &[&str])] = &[
    ("chats", &["chats", "chat"]),
    ("paco", &["paco", "paco's"]),
    ("look", &["look", "looks"]),
    ("terminal", &["terminal"]),
    ("permission", &["permission", "permissions"]),
    ("privacy", &["privacy"]),
    (tools_tab::SKILLS, &["skills"]),
    (tools_tab::TOOLS, &["tools"]),
];

pub(super) fn understand(text: &str) -> Option<Wanted> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '.')
        .map(|w| w.trim_matches('.'))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    // Around the thing itself, and nobody means more by them.
    const AROUND: &[&str] = &[
        "open", "show", "me", "the", "a", "go", "to", "bring", "up", "take", "please", "can",
        "could", "you", "i", "want", "see", "where", "is", "are", "for", "of", "in", "find",
        "which", "do", "has", "change", "set", "your", "talkos", "looking", "i'm", "im", "switch",
        "with", "settings", "setting", "menu", "tab", "tabs", "my", "let", "part",
    ];
    let named = TABS
        .iter()
        .find(|(_, words)| has(words))
        .map(|(name, _)| *name);
    let about: Vec<String> = words
        .iter()
        .filter(|w| !AROUND.contains(w) && !TABS.iter().any(|(_, tab)| tab.contains(w)))
        .map(|w| w.to_string())
        .collect();
    // "Remove the x from your menu" is about the menu, and no wish to see it.
    let another_way = |w: &String| super::claims::CHANGES.contains(&w.as_str());
    if about.iter().any(another_way) {
        return None;
    }
    let settings = has(&["settings", "setting"]);
    let menu = has(&["menu"]);
    // "Your" settings are not the ones of the computer or of an app.
    let ours = has(&["your", "talkos", "paco", "paco's"]);
    let mine = match () {
        // What is set is an answer, and not a menu to look it up in.
        () if words.len() > 12 || has(&["what", "what's", "how", "why"]) => false,
        () if has(&["tab"]) && (named.is_some() || ours) => about.is_empty() || ours,
        () if (settings || menu) && ours => true,
        () if settings && about.is_empty() => {
            matches!(named, Some("terminal" | "permission" | "chats")) && words.len() <= 5
        }
        () => menu && about.is_empty() && named.is_none(),
    };
    mine.then_some(Wanted { tab: named, about })
}

/// The tab that has a setting by that name.
fn has_it(menu: &Menu, about: &[String]) -> Option<String> {
    let stem = |word: &str| word.trim_end_matches('s').to_lowercase();
    let fits = |label: &str| {
        let label: Vec<String> = label.split(' ').map(stem).collect();
        about.iter().filter(|w| label.contains(&stem(w))).count()
    };
    let of = |tab: &Tab| {
        let titles = tab.sections.iter().map(|section| section.title.as_str());
        let rows = tab.sections.iter().flat_map(|section| &section.rows);
        // Neither a chat nor something to try is a setting.
        let rows = rows.filter(|row| ![Kind::Chat, Kind::Try].contains(&row.kind));
        titles
            .chain(rows.map(|row| row.label.as_str()))
            .map(fits)
            .max()
            .unwrap_or(0)
    };
    // The groups of skills have names like settings, and are none.
    let tabs = menu.tabs.iter().filter(|tab| !tools_tab::is_a_list(tab));
    let best = tabs.max_by_key(|tab| of(tab))?;
    (of(best) > 0).then(|| best.name.clone())
}

/// How many commands the slider can keep. Any other number by asking.
const AMOUNTS: &[u32] = &[1, 10, 50, 100, 200, 500, 1000, 2000, 5000, 10_000, 50_000];

pub(super) fn row(label: &str, kind: Kind, choices: &[(&str, &str)], now: Option<usize>) -> Row {
    Row {
        label: label.to_string(),
        kind,
        choices: choices
            .iter()
            .map(|(label, say)| Choice {
                label: (*label).to_string(),
                say: (*say).to_string(),
            })
            .collect(),
        now,
        beside: None,
        about: None,
        more: None,
        aside: None,
    }
}

impl Row {
    fn about(mut self, says: &str) -> Self {
        self.about = Some(says.to_string());
        self
    }

    /// What it does and what each choice means, only for who asks.
    pub(super) fn more(mut self, says: &str) -> Self {
        self.more = Some(says.to_string());
        self
    }
}

pub(super) fn switch(label: &str, off: &str, on: &str, now: bool) -> Row {
    let choices = [(t!("menu.off"), off), (t!("menu.on"), on)];
    row(label, Kind::Switch, &choices, Some(usize::from(now)))
}

pub(super) fn pick(label: &str, choices: &[(&str, &str)], now: Option<usize>) -> Row {
    row(label, Kind::Pick, choices, now)
}

fn place(how: Housekeeping) -> usize {
    match how {
        Housekeeping::Off => 0,
        Housekeeping::AskFirst => 1,
        Housekeeping::EveryDay => 2,
    }
}

/// Any other number of minutes by asking. It gets its place in between.
fn away_means(now: u32) -> Row {
    let mut minutes = vec![5, 10, 20, 30, 60];
    if !minutes.contains(&now) {
        minutes.push(now);
        minutes.sort_unstable();
    }
    let all: Vec<(String, String)> = minutes
        .iter()
        .map(|n| (n.to_string(), format!("away means {n} minutes")))
        .collect();
    let all: Vec<(&str, &str)> = all.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    pick(
        t!("menu.away_means"),
        &all,
        minutes.iter().position(|n| *n == now),
    )
    .more(t!("menu_more.away"))
}

fn commands_to_keep(keep: Keep) -> Row {
    let mut amounts: Vec<Keep> = AMOUNTS.iter().copied().map(Keep::Newest).collect();
    amounts.push(Keep::NoLimit);
    // One that was asked for by its number has its own place in between.
    if !amounts.contains(&keep) {
        amounts.push(keep);
        amounts.sort_by_key(|keep| match keep {
            Keep::Newest(most) => *most,
            Keep::NoLimit => u32::MAX,
        });
    }
    Row {
        label: t!("menu.terminal_history").to_string(),
        kind: Kind::Slide,
        now: amounts.iter().position(|one| *one == keep),
        choices: amounts
            .into_iter()
            .map(|keep| Choice {
                label: match keep {
                    Keep::Newest(most) => most.to_string(),
                    Keep::NoLimit => t!("menu.no_limit").to_string(),
                },
                say: keep_in_words(keep),
            })
            .collect(),
        beside: None,
        about: None,
        more: None,
        aside: None,
    }
}

/// Every five percent, and where it is now.
fn percents(label: &str, now: Option<u8>, say: impl Fn(u8) -> String) -> Row {
    let mut steps: Vec<u8> = (0..=20).map(|step| step * 5).collect();
    if let Some(now) = now.filter(|now| !steps.contains(now)) {
        steps.push(now);
        steps.sort_unstable();
    }
    Row {
        label: label.to_string(),
        kind: Kind::Slide,
        now: now.and_then(|now| steps.iter().position(|one| *one == now)),
        choices: steps
            .into_iter()
            .map(|percent| Choice {
                label: format!("{percent}%"),
                say: say(percent),
            })
            .collect(),
        beside: None,
        about: None,
        more: None,
        aside: None,
    }
}

fn his_volume(now: u8) -> Row {
    percents(t!("menu.volume_of_his_voice"), Some(now), |percent| {
        format!("set your voice to {percent}%")
    })
}

/// The network in a few words, from what NetworkManager lists: type, state
/// and name on each line, and how far it reaches on the last.
fn network_in_words(listed: &str) -> String {
    let (devices, reaches) = listed.split_once("==").unwrap_or((listed, ""));
    let on = devices.lines().find_map(|line| {
        let (kind, rest) = line.split_once(':')?;
        let (state, name) = rest.split_once(':')?;
        let real = ["ethernet", "wifi", "gsm"].contains(&kind);
        (real && state.starts_with("connected")).then(|| match kind {
            "wifi" => name.replace("\\:", ":"),
            "gsm" => t!("menu.mobile").to_string(),
            _ => t!("menu.by_cable").to_string(),
        })
    });
    match (on, reaches.trim()) {
        (None, _) => t!("menu.not_connected").to_string(),
        (Some(name), "none" | "limited") => t!("menu.no_internet", name = name),
        (Some(name), "portal") => t!("menu.sign_in_first", name = name),
        (Some(name), _) => t!("menu.connected", name = name),
    }
}

fn network_picture(listed: &str) -> Picture {
    let (devices, reaches) = listed.split_once("==").unwrap_or((listed, ""));
    let on = |kind: &str| {
        let begins = format!("{kind}:connected");
        devices.lines().any(|line| line.starts_with(&begins))
    };
    match () {
        () if ["none", "limited", "portal"].contains(&reaches.trim()) => Picture::Offline,
        () if on("ethernet") => Picture::Cable,
        () if on("wifi") => Picture::Wireless,
        () if on("gsm") => Picture::Mobile,
        () => Picture::Offline,
    }
}

/// "83" and "Discharging", from the battery that a computer may not have.
fn battery_in_words(listed: &str) -> Option<String> {
    let percent = listed.lines().next()?.trim().parse::<u8>().ok()?;
    let charging = listed
        .lines()
        .nth(1)
        .is_some_and(|how| how.trim() == "Charging");
    Some(match charging {
        true => t!("menu.power_and_charging", percent = percent),
        false => t!("menu.power_and_battery", percent = percent),
    })
}

/// Where the window is, from what the desktop part keeps.
struct Window {
    side: Option<usize>,
    /// Of the height, or of the width at a side.
    share: Option<f64>,
    above: bool,
    everywhere: bool,
    /// A desktop of its own, or a window among the others. `None` where the
    /// desktop has no such choice yet.
    own: Option<bool>,
    goes_along: bool,
    /// The web has a desktop of its own, too.
    web_apart: bool,
    spare: bool,
    /// The buttons to the desktops beside each.
    ways: bool,
    /// Which of [`WAY_LOOKS`] they have. `None` where there is no choice yet.
    way_look: Option<usize>,
    /// Whether a click on the time opens the calendar, and two the other one.
    time_opens: Option<bool>,
}

const SIDES: &[(&str, &str, &str)] = &[
    ("top", "menu.top", "snap to the top"),
    ("left", "menu.left", "snap to the left"),
    ("right", "menu.right", "snap to the right"),
    ("bottom", "menu.bottom", "snap to the bottom"),
    ("free", "menu.free", "unsnap"),
];

const BARS: [(Option<Side>, &str, &str); 5] = [
    (None, "menu.opposite", "keep the task bar across from you"),
    (Some(Side::Top), "menu.top", "put the task bar at the top"),
    (
        Some(Side::Left),
        "menu.left",
        "put the task bar on the left",
    ),
    (
        Some(Side::Right),
        "menu.right",
        "put the task bar on the right",
    ),
    (
        Some(Side::Bottom),
        "menu.bottom",
        "put the task bar at the bottom",
    ),
];

/// How the buttons to the other desktops look.
const WAY_LOOKS: [(&str, &str, &str); 3] = [
    (
        "names",
        "own_desktop.names",
        "set the desktop button look to names",
    ),
    (
        "arrows",
        "own_desktop.arrows",
        "set the desktop button look to arrows",
    ),
    (
        "dots",
        "own_desktop.dots",
        "set the desktop button look to dots",
    ),
];

const SIZES: [(&str, &str); 3] = [
    ("menu.slim", "make this window a slim line"),
    ("menu.60", "make this window 60% of the screen"),
    ("menu.large", "make this window 90% of the screen"),
];

impl Window {
    fn read(kept: &str) -> Self {
        let value = |key: &str| {
            kept.lines().find_map(|line| {
                let (name, value) = line.strip_prefix("org.talkos.desktop ")?.split_once(' ')?;
                (name == key).then(|| value.trim().trim_matches('\'').to_string())
            })
        };
        let side = value("window-place").unwrap_or_default();
        let share = match side.as_str() {
            "left" | "right" => "width-share",
            _ => "height-share",
        };
        Self {
            side: SIDES.iter().position(|(name, _, _)| *name == side),
            share: value(share).and_then(|share| share.parse().ok()),
            above: value("window-above").as_deref() == Some("true"),
            everywhere: value("window-everywhere").as_deref() == Some("true"),
            own: value("own-desktop").map(|way| way == "own"),
            goes_along: value("own-goes-along").as_deref() != Some("false"),
            web_apart: value("web-apart").as_deref() != Some("false"),
            spare: value("spare-desktop").as_deref() == Some("true"),
            ways: value("way-buttons").as_deref() != Some("false"),
            time_opens: value("time-opens").map(|what| what == "calendar"),
            way_look: value("way-look")
                .map(|look| WAY_LOOKS.iter().position(|w| w.0 == look).unwrap_or(0)),
        }
    }

    /// Left or right, where half the screen is the usual size.
    fn upright(&self) -> bool {
        self.side
            .is_some_and(|side| ["left", "right"].contains(&SIDES[side].0))
    }

    fn size(&self) -> Option<usize> {
        let usual = if self.upright() { 0.5 } else { 0.6 };
        match self.share? {
            share if share < 0.12 => Some(0),
            share if (share - usual).abs() < 0.03 => Some(1),
            share if share > 0.8 => Some(2),
            _ => None,
        }
    }

    fn section(&self, dock: Option<(bool, Side)>, opposite: bool) -> Section {
        let own = self.own.map(|own| {
            let ways = [
                (t!("own_desktop.a_window"), super::own_desktop::WINDOW),
                (t!("own_desktop.one_of_his_own"), super::own_desktop::TAKE),
            ];
            pick(t!("own_desktop.paco_has"), &ways, Some(usize::from(own)))
                .more(t!("menu_more.own_desktop"))
        });
        if self.own == Some(true) {
            let along = switch(
                t!("own_desktop.take_me_along"),
                "stay here when you open something on another desktop",
                "always take me there when you open something on another desktop",
                self.goes_along,
            );
            // The dock is on the usual one, and wherever they like it there.
            // Only "opposite" says nothing without a window of his.
            let bar = dock.map(|(_, side)| {
                let bars: Vec<(&str, &str)> = BARS
                    .iter()
                    .filter(|(at, _, _)| at.is_some())
                    .map(|(_, name, say)| (lang::text(name), *say))
                    .collect();
                let now = BARS
                    .iter()
                    .filter_map(|(at, _, _)| *at)
                    .position(|at| at == side);
                pick(t!("menu.task_bar"), &bars, now).more(t!("menu_more.task_bar_there"))
            });
            let along = along.more(t!("menu_more.take_me_along"));
            let web = switch(
                t!("own_desktop.the_web_has"),
                "don't give the web its own desktop",
                "give the web its own desktop",
                self.web_apart,
            );
            let web = web.more(t!("menu_more.web_apart"));
            let ways = switch(
                t!("own_desktop.buttons_on_top"),
                "turn off the same bar on every desktop",
                "turn on the same bar on every desktop",
                self.ways,
            );
            let ways = ways.more(t!("menu_more.buttons_on_top"));
            let spare = switch(
                t!("own_desktop.spare"),
                "don't keep an empty desktop ready",
                "keep an empty desktop ready",
                self.spare,
            );
            let spare = spare.more(t!("menu_more.spare"));
            let look = self.way_look.filter(|_| self.ways).map(|now| {
                let looks = WAY_LOOKS.map(|(_, name, say)| (lang::text(name), say));
                pick(t!("own_desktop.way_look"), &looks, Some(now)).more(t!("menu_more.way_look"))
            });
            let time = self.time_opens.filter(|_| self.ways).map(|calendar| {
                let opens = [
                    (
                        t!("own_desktop.settings"),
                        "set what the time opens to settings",
                    ),
                    (
                        t!("own_desktop.calendar"),
                        "set what the time opens to calendar",
                    ),
                ];
                let opens = pick(
                    t!("own_desktop.time_opens"),
                    &opens,
                    Some(usize::from(calendar)),
                );
                opens.more(t!("menu_more.time_opens"))
            });
            let rows = own.into_iter().chain([web, along, ways]).chain(look);
            let rows = rows.chain(time);
            let rows = rows.chain(bar).chain([spare]);
            return section(t!("menu.where_things_sit"), rows.collect());
        }
        let sides: Vec<(&str, &str)> = SIDES
            .iter()
            .map(|(_, name, say)| (lang::text(name), *say))
            .collect();
        let mut rows =
            vec![pick(t!("menu.smart_terminal"), &sides, self.side).more(t!("menu_more.window"))];
        rows.splice(0..0, own);
        // A loose one is as big as it was pulled.
        if self.side.is_some_and(|side| SIDES[side].0 != "free") {
            let mut sizes = SIZES.map(|(name, say)| (lang::text(name), say));
            if self.upright() {
                sizes[1] = (t!("menu.half"), "make this window 50% of the screen");
            }
            rows.push(pick(t!("menu.its_size"), &sizes, self.size()).more(t!("menu_more.size")));
        }
        if let Some((_, side)) = dock {
            let bars = BARS.map(|(_, name, say)| (lang::text(name), say));
            let now = match opposite {
                true => Some(0),
                false => BARS.iter().position(|(at, _, _)| *at == Some(side)),
            };
            rows.push(pick(t!("menu.task_bar"), &bars, now).more(t!("menu_more.task_bar")));
        }
        let in_front = switch(
            t!("menu.in_front_of_other_windows"),
            "don't stay on top",
            "stay on top",
            self.above,
        );
        rows.push(in_front.more(t!("menu_more.in_front")));
        let everywhere = switch(
            t!("menu.on_every_desktop"),
            "stay on one desktop only",
            "be on every desktop",
            self.everywhere,
        );
        rows.push(everywhere.more(t!("menu_more.everywhere")));
        section(t!("menu.where_things_sit"), rows)
    }
}

fn deed(label: &str, say: &str) -> Row {
    row(label, Kind::Deed, &[(label, say)], None)
}

pub(super) fn tab(name: &str, title: &str, sections: Vec<Section>) -> Tab {
    Tab {
        name: name.to_string(),
        title: title.to_string(),
        sections,
        leads: None,
        inside: None,
        note: None,
        example: example(name).map(str::to_string),
    }
}

fn example(tab: &str) -> Option<&'static str> {
    Some(match tab {
        "chats" => t!("menu.say_for_chats"),
        "paco" => t!("menu.say_for_paco"),
        "look" => t!("menu.say_for_look"),
        "terminal" => t!("menu.say_for_terminal"),
        "permission" => t!("menu.say_for_permission"),
        "privacy" => t!("menu.say_for_privacy"),
        EACH => t!("menu.say_for_updates"),
        FOLDERS => t!("menu.say_for_folders"),
        how_they_talk::PAGE => t!("how_you_talk.say_for_it"),
        frustrated::PAGE => t!("went_wrong.say_for_it"),
        permissions::ALWAYS => t!("menu.say_for_always"),
        _ => return None,
    })
}

pub(super) fn section(title: &str, rows: Vec<Row>) -> Section {
    Section {
        title: title.to_string(),
        rows,
    }
}

/// What people look for in the corner of a screen.
fn the_computer(ask: Look, wants: &dyn Fn(Corner) -> bool) -> Vec<Icon> {
    let mut icons = Vec::new();
    if wants(Corner::Network) {
        icons.push(the_network(ask));
    }
    if wants(Corner::Notifications) {
        icons.push(the_banners(ask));
    }
    if wants(Corner::Volume) {
        icons.extend(the_sound(ask));
    }
    if wants(Corner::Power) {
        icons.push(the_power(ask));
    }
    let look = Theme::load();
    for icon in &mut icons {
        icon.places = places(icon.picture, &look);
    }
    icons
}

fn the_banners(ask: Look) -> Icon {
    let banners = ask("gsettings get org.gnome.desktop.notifications show-banners");
    let quiet = banners.stdout.trim() == "false";
    let (picture, about, say) = match quiet {
        true => (
            Picture::BellOff,
            t!("menu.notifications_are_off"),
            "turn off do not disturb",
        ),
        false => (
            Picture::Bell,
            t!("menu.notifications_are_on"),
            "turn on do not disturb",
        ),
    };
    Icon {
        picture,
        about: about.to_string(),
        press: Some(say.to_string()),
        title: String::new(),
        rows: Vec::new(),
        places: Vec::new(),
    }
}

fn the_power(ask: Look) -> Icon {
    let battery = ask(
        "cat /sys/class/power_supply/BAT*/capacity /sys/class/power_supply/BAT*/status 2>/dev/null",
    );
    let battery = battery_in_words(&battery.stdout);
    Icon {
        picture: Picture::Power,
        about: battery.clone().unwrap_or(t!("menu.power").to_string()),
        press: None,
        title: battery.unwrap_or_default(),
        rows: vec![
            deed(t!("menu.lock"), "lock the screen"),
            deed(t!("menu.sleep"), "sleep"),
            deed(t!("menu.log_out"), "log out"),
            deed(t!("menu.restart"), "restart the computer"),
            deed(t!("menu.restart_to_the_bios"), "restart to the bios"),
            deed(t!("menu.shut_down"), "shut down the computer"),
        ],
        places: Vec::new(),
    }
}

fn the_network(ask: Look) -> Icon {
    let read = ask(
        "nmcli -t -f TYPE,STATE,CONNECTION device 2>/dev/null; echo ==; \
         nmcli -t -f CONNECTIVITY general 2>/dev/null",
    );
    let words = network_in_words(&read.stdout);
    let wireless = read.stdout.lines().any(|line| line.starts_with("wifi:"));
    let page = match wireless {
        true => deed(t!("menu.wifi_settings"), "open wifi settings"),
        false => deed(t!("menu.network_settings"), "open network settings"),
    };
    Icon {
        picture: network_picture(&read.stdout),
        about: t!("menu.network_is", how = words),
        press: None,
        title: words,
        rows: vec![page],
        places: Vec::new(),
    }
}

/// `None` when nothing here can make a sound.
fn the_sound(ask: Look) -> Option<Icon> {
    let read = ask("wpctl get-volume @DEFAULT_AUDIO_SINK@");
    let volume = read
        .stdout
        .split_whitespace()
        .find_map(|word| word.parse::<f64>().ok())
        .filter(|_| read.success())?;
    let muted = read.stdout.contains("MUTED");
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let percent = (volume * 100.0).round().clamp(0.0, 100.0) as u8;
    let mut slide = percents("", Some(percent), |percent| {
        format!("set the volume to {percent}%")
    });
    let (label, say) = match muted {
        true => (t!("menu.unmute"), "unmute"),
        false => (t!("menu.mute"), "mute"),
    };
    slide.beside = Some(Choice {
        label: label.to_string(),
        say: say.to_string(),
    });
    Some(Icon {
        picture: match muted {
            true => Picture::SoundOff,
            false => Picture::Sound(percent),
        },
        about: match muted {
            true => t!("menu.sound_is_off").to_string(),
            false => t!("menu.sound_is", percent = percent),
        },
        press: None,
        title: t!("menu.sound").to_string(),
        rows: vec![slide],
        places: Vec::new(),
    })
}

impl Assistant {
    /// New ones, and the ones from before. All of those go to the window, and it
    /// shows the first few.
    fn chats_to_open(&self) -> Vec<Section> {
        let private = match self.is_private() {
            true => (t!("menu.end_private_chat"), "end the private chat"),
            false => (t!("menu.private_chat"), "private chat"),
        };
        let start = row(
            "",
            Kind::Deeds,
            &[
                (t!("menu.new_chat"), "new chat"),
                private,
                (t!("menu.all_chats"), "show my chats"),
            ],
            None,
        );
        let mut before: Vec<Row> = self
            .chat_lines(usize::MAX)
            .into_iter()
            .map(|chat| {
                let (when, open) = match chat.open {
                    true => (t!("menu.this_one"), "show our chat".to_string()),
                    false => (chat.when.as_str(), format!("open chat {}", chat.id)),
                };
                let delete = format!("delete chat {}", chat.id);
                let choices = [(when, open.as_str()), (t!("menu.delete"), &delete)];
                row(&chat.title, Kind::Chat, &choices, None)
            })
            .collect();
        if before.len() > CHATS {
            before.push(row("", Kind::More, &[(t!("chats.older"), "")], None));
        }
        vec![section("", vec![start]), section("", before)]
    }

    /// Formulas in words or in signs, several things as a list or in
    /// sentences, and whether he sounds like himself.
    fn how_answers_look(&self) -> Vec<Row> {
        let paco = &self.settings.paco;
        let math = pick(
            t!("shape.math"),
            &[
                (t!("shape.with_words"), "show math in words"),
                (t!("shape.with_signs"), "show math in signs"),
            ],
            Some(usize::from(!paco.math_in_words)),
        );
        let lists = pick(
            t!("shape.lists"),
            &[
                (t!("shape.as_a_list"), "use bullet points again"),
                (t!("shape.as_sentences"), "no bullet points"),
            ],
            Some(usize::from(!paco.makes_lists)),
        );
        let counts = pick(
            t!("shape.statistics"),
            &[
                (t!("shape.like_excel"), "count statistics like excel"),
                (t!("shape.like_books"), "count statistics like a textbook"),
            ],
            Some(usize::from(!paco.counts_like_excel)),
        );
        let counts = counts.more(t!("menu_more.statistics"));
        let character = pick(
            t!("shape.character"),
            &[
                (t!("shape.on"), "turn your character on"),
                (t!("shape.off"), "turn your character off"),
            ],
            Some(usize::from(!paco.character)),
        );
        let character = character.more(t!("menu_more.character"));
        vec![math.more(t!("menu_more.math")), lists, counts, character]
    }

    /// Where he thinks and where he speaks are two things that look alike, so
    /// they stand together and say it in the same words.
    fn about_paco(&self) -> Vec<Row> {
        let set = &self.settings;
        let mode = self.status().mode;
        let voice = pick(
            t!("menu.he_speaks"),
            &[
                (t!("menu.on_this_computer"), "use the local voice"),
                (t!("menu.in_the_cloud"), "use the cloud voice"),
            ],
            Some(usize::from(set.voice.cloud)),
        );
        let mut rows = vec![
            pick(
                t!("menu.he_thinks"),
                &[
                    (t!("menu.on_this_computer"), "local only"),
                    (t!("menu.here_first"), "local first"),
                    (t!("menu.in_the_cloud"), "use the cloud"),
                ],
                Some(match mode {
                    AiMode::Local => 0,
                    AiMode::Auto => 1,
                    AiMode::Cloud => 2,
                }),
            )
            .more(t!("menu_more.thinks")),
            pick(
                t!("menu.thinking"),
                &[
                    (t!("menu.low"), thinking::LOW),
                    (t!("menu.high"), thinking::HIGH),
                ],
                Some(match set.ai.thinking {
                    Thinking::Low => 0,
                    Thinking::High => 1,
                }),
            )
            .more(t!("menu_more.thinking")),
            switch(
                t!("menu.asks_before_the_cloud"),
                goes_along::DONT_ASK,
                goes_along::ASK_FIRST,
                set.cloud.ask_first,
            )
            .more(t!("menu_more.asks_before_the_cloud")),
            switch(
                t!("menu.local_takes_over"),
                reads_at_once::DOESNT,
                reads_at_once::GOES_ON,
                set.cloud.local_takes_over,
            )
            .more(t!("menu_more.local_takes_over")),
            switch(
                t!("menu.old_talk_may_go"),
                old_talk::STAYS,
                old_talk::MAY_GO,
                set.cloud.share_personal_context,
            )
            .more(t!("menu_more.old_talk_may_go")),
            pick(
                t!("menu.reads_at_once"),
                &[
                    (t!("menu.usual_amount"), "read the usual amount at once"),
                    (t!("menu.more_of_it"), "read more at once"),
                    (
                        t!("menu.the_most"),
                        "read as much at once as this PC can take",
                    ),
                ],
                Some(reads_at_once::step(set.local.context_tokens)),
            )
            .more(t!("menu_more.reads_at_once")),
            voice.more(t!("menu_more.voice")),
            his_volume(set.voice.volume),
            switch(
                t!("menu.paco_speaks_out_loud"),
                "be quiet",
                "speak out loud",
                set.voice.speak,
            ),
            pick(
                t!("menu.paco_brings_things_up"),
                &[
                    (t!("menu.never"), "only bring things up when I ask"),
                    (t!("menu.what_matters"), "only bring up what matters"),
                    (t!("menu.always"), "bring up everything you notice"),
                ],
                Some(match set.paco.brings_up {
                    BringsUp::WhenAsked => 0,
                    BringsUp::WhatMatters => 1,
                    BringsUp::Everything => 2,
                }),
            )
            .more(t!("menu_more.brings_up")),
            self.where_the_save_button_goes(),
        ];
        // Listening doesn't work well enough yet to be offered. Who has it on
        // finds the way to turn it off.
        if set.voice.listen {
            let after = rows.len() - 2;
            rows.insert(
                after,
                switch(
                    t!("menu.microphone"),
                    "microphone off",
                    "microphone on",
                    true,
                ),
            );
        }
        rows
    }

    /// The two that most people want, the one they chose, and any other.
    fn where_the_save_button_goes(&self) -> Row {
        let now = self.save_button();
        let mut places = vec![
            (
                t!("menu.desktop_folder").to_string(),
                "the save button saves to Desktop",
            ),
            (
                t!("menu.downloads_folder").to_string(),
                "the save button saves to Downloads",
            ),
        ];
        let is = |name: &str| {
            let usual = self.known_folder(name);
            now.as_ref()
                .zip(usual)
                .is_some_and(|(now, usual)| now.1 == usual)
        };
        let at = match (is("desktop"), is("downloads"), &now) {
            (true, ..) => Some(0),
            (_, true, _) => Some(1),
            (_, _, Some((name, _))) => {
                places.push((name.clone(), super::save_it::CHOOSE));
                Some(2)
            }
            _ => None,
        };
        places.push((
            t!("menu.another_folder").to_string(),
            super::save_it::CHOOSE,
        ));
        let places: Vec<(&str, &str)> = places
            .iter()
            .map(|(name, say)| (name.as_str(), *say))
            .collect();
        pick(t!("menu.save_button"), &places, at).more(t!("menu_more.save_button"))
    }

    /// What he can see and what he keeps of it.
    fn about_privacy(&self) -> Vec<Row> {
        let set = &self.settings;
        let count = set.files.indexed_folders.len();
        let many = match count {
            0 => t!("menu.no_folder").to_string(),
            count => t!("menu.folders", count = count),
        };
        let sees = self.how_it_sees_the_terminal();
        let mut history = commands_to_keep(set.terminal.keep);
        history.more = Some(t!("menu_more.history").to_string());
        vec![
            row(
                t!("menu.inside_your_files"),
                Kind::Opens,
                &[(&many, FOLDERS)],
                None,
            )
            .more(t!("menu_more.folders")),
            self.row_for_how_they_talk(),
            self.row_for_what_went_wrong(),
            self.row_for_what_he_read(),
            switch(
                t!("menu.the_window_in_front_when_you"),
                "don't look at my screen",
                "look at my screen when I ask",
                set.screen.look,
            )
            .more(t!("menu_more.in_front_of_you")),
            pick(
                t!("menu.system_terminal"),
                &[
                    (t!("menu.always"), "always watch my terminal"),
                    (t!("menu.until_i_log_out"), "see my terminal just this time"),
                    (t!("menu.never"), "never look at my terminal"),
                ],
                sees.map(|sees| match sees {
                    See::Always => 0,
                    See::ThisTime => 1,
                    See::Never => 2,
                }),
            )
            .more(t!("menu_more.system_terminal")),
            history,
            row(
                "",
                Kind::Shows,
                &[
                    (t!("menu.see_them"), "show my terminal history"),
                    (t!("menu.delete_them"), "delete my command history"),
                ],
                None,
            ),
            row(
                t!("menu.paco_knows"),
                Kind::Shows,
                &[(t!("menu.show_it"), "what do you know about me")],
                None,
            ),
            Page::Export.leads_there(),
            Page::Delete.leads_there(),
        ]
    }

    /// Each folder with its own way off, the newest on top, and one more.
    fn folders_he_reads(&self) -> Vec<Section> {
        let folders = self.read_folders();
        let title = match folders.is_empty() {
            true => t!("menu.he_reads_none"),
            false => t!("menu.he_reads_nothing_else"),
        };
        let files = &self.settings.files;
        let closed = files.may.iter().filter(|(_, may)| **may == May::Never);
        let closed = closed.map(|(folder, _)| (folder.clone(), String::new()));
        let mut all: Vec<(String, String)> = folders.into_iter().chain(closed).collect();
        all.dedup_by(|a, b| a.0 == b.0);
        let lines = all.into_iter().map(|(folder, says)| {
            let levels = [May::Never, May::Read, May::Change];
            let say = levels.map(|may| said_for(may, &folder));
            let choices = [
                (t!("folder_levels.never_label"), say[0].as_str()),
                (t!("folder_levels.read"), say[1].as_str()),
                (t!("folder_levels.change"), say[2].as_str()),
            ];
            let may = files.may.get(&folder).copied().unwrap_or(May::Change);
            let row = pick(&folder, &choices, levels.iter().position(|one| *one == may));
            if says.is_empty() {
                return row;
            }
            // Only what is new about it stands there, and the rest is asked for.
            match () {
                () if !crate::core::paths::expand_home(&folder).is_dir() => row.about(&says),
                () if self.has_to_read && self.is_the_newest(&folder) => {
                    row.about(t!("read_in.reading_it")).more(&says)
                }
                () => row.more(&says),
            }
        });
        let more = self.which_to_add();
        let more: Vec<(&str, &str)> = more
            .choices
            .iter()
            .map(|choice| (choice.label.as_str(), choice.say.as_str()))
            .collect();
        let mut lines: Vec<Row> = lines.collect();
        // Only where the system does hold him to it.
        if lock::holds() {
            let private = row(t!("folder_levels.private"), Kind::Shows, &[], None);
            lines.push(
                private
                    .about(t!("folder_levels.private_about"))
                    .more(t!("folder_levels.private_more")),
            );
        }
        vec![
            section(title, lines),
            section(t!("menu.new_one"), vec![row("", Kind::Acts, &more, None)]),
        ]
    }

    fn is_the_newest(&self, folder: &str) -> bool {
        let newest = self.settings.files.indexed_folders.last();
        newest.is_some_and(|newest| newest == folder)
    }

    fn about_commands(&self) -> Vec<Row> {
        let set = &self.settings;
        vec![
            pick(
                t!("menu.newest"),
                &[
                    (t!("menu.on_top"), "newest at the top"),
                    (t!("menu.at_the_bottom"), "newest at the bottom"),
                ],
                Some(usize::from(set.window.newest_at_bottom)),
            ),
            pick(
                t!("menu.player_line"),
                &[
                    (t!("menu.show_it"), super::players::SHOW_IT),
                    (t!("menu.hide_it"), super::players::HIDE_IT),
                ],
                Some(usize::from(set.window.hides_player)),
            )
            .more(t!("menu_more.player_line")),
            pick(
                t!("menu.when_i_mistype"),
                &[
                    (t!("menu.always_ask"), "always ask before you fix a typo"),
                    (
                        t!("menu.ask_if_it_changes"),
                        "ask about a typo only before changes",
                    ),
                    (t!("menu.just_fix_it"), "fix my typos without asking"),
                ],
                Some(match set.commands.typos {
                    Typos::Ask => 0,
                    Typos::Looks => 1,
                    Typos::Always => 2,
                }),
            )
            .more(t!("menu_more.typos")),
            pick(
                t!("menu.show_the_commands_behind_it"),
                &[
                    (t!("menu.when_i_ask"), "show the commands when i ask"),
                    (t!("menu.always"), "always show the commands"),
                    (t!("menu.never"), "never show the commands"),
                ],
                Some(match set.commands.show {
                    Showing::Asked => 0,
                    Showing::Always => 1,
                    Showing::Never => 2,
                }),
            ),
            switch(
                t!("drawn.in_here"),
                drawn_here::APART,
                drawn_here::HERE,
                !set.window.programs_apart,
            )
            .more(t!("menu_more.drawn")),
            switch(
                t!("menu.time_in_the_bar"),
                clock::HIDE,
                clock::SHOW,
                Theme::load().clock != Clock::Gone,
            )
            .more(t!("menu_more.time")),
            switch(
                t!("menu.mic_button"),
                "hide the mic button",
                "show the mic button",
                set.window.shows_mic,
            )
            .more(t!("menu_more.mic")),
        ]
    }

    fn without_asking(&self) -> Vec<Row> {
        let approved = &self.settings.commands.approved;
        vec![
            switch(
                t!("menu.change_files"),
                "ask before you change files",
                "always approve changes to files",
                approved.files,
            )
            .more(t!("menu_more.change_files")),
            switch(
                t!("menu.change_settings"),
                "ask before you change settings",
                "always approve changes to settings",
                approved.settings,
            )
            .more(t!("menu_more.change_settings")),
            switch(
                t!("menu.delete_with_a_way_back"),
                "ask before you delete",
                "always approve deletes",
                approved.deletes,
            )
            .more(t!("menu_more.trash")),
            switch(
                t!("menu.what_cant_come_back"),
                "ask before what can't come back",
                "always approve what can't come back",
                approved.for_good,
            )
            .more(t!("menu_more.for_good")),
            switch(
                t!("menu.update_everything"),
                "ask me again before updates",
                "stop asking me before updates",
                self.updates_go_ahead(),
            )
            .more(t!("menu_more.update_everything")),
        ]
    }

    /// All updates at once, each on its own behind a line, what they leave
    /// behind, and when that is.
    fn what_gets_newer(&self, there: There) -> Vec<Row> {
        let of: Vec<_> = UPDATES
            .into_iter()
            .filter(|part| there.has(*part))
            .map(|part| self.is_set(part, there))
            .collect();
        let same = of.iter().all(|how| *how == of[0]).then(|| of[0]).flatten();
        let mut all = pick(
            t!("menu.updates"),
            &[
                (t!("menu.never"), "stop updating my computer by yourself"),
                (
                    t!("menu.ask_me_each_time"),
                    "ask me before you update my computer by yourself",
                ),
                (
                    t!("menu.when_im_away"),
                    "take care of my computer when I'm away",
                ),
            ],
            same.map(place),
        );
        let alone = of.len() == 1 && !there.firmware;
        all.more = Some(t!("menu_more.updates").to_string());
        all.about = same.is_none().then(|| t!("menu.mixed").to_string());
        let mut rows = vec![all];
        if !alone {
            rows.push(row(
                t!("menu.each_on_its_own"),
                Kind::Opens,
                &[(t!("menu.open_it"), EACH)],
                None,
            ));
        }
        rows.push(self.row_of(Part::CleanUp, there));
        if !self.runs_while_away(there).is_empty() {
            rows.push(away_means(self.settings.paco.away_minutes));
        } else if self.has_the_permission() {
            // Given once and not used any more. It stays until they say so,
            // and here they can see that.
            let take_back = deed(
                t!("housekeeping.take_it_back"),
                "take back the permission for updates",
            );
            rows.push(take_back.about(t!("menu.nothing_uses_it")));
        }
        rows
    }

    fn row_of(&self, part: Part, there: There) -> Row {
        let (label, more, says): (_, _, [&str; 3]) = match part {
            Part::System => (
                t!("menu.talkos"),
                t!("menu_more.talkos"),
                [
                    "stop updating TalkOS by yourself",
                    "ask me before you update TalkOS by yourself",
                    "update TalkOS when I'm away",
                ],
            ),
            Part::Snaps => (
                t!("menu.snap_apps"),
                t!("menu_more.snaps"),
                [
                    "never update my snaps",
                    "ask me before you update my snaps by yourself",
                    "update my snaps when I'm away",
                ],
            ),
            Part::Flatpaks => (
                t!("menu.flatpak_apps"),
                t!("menu_more.flatpaks"),
                [
                    "never update my flatpaks",
                    "ask me before you update my flatpaks by yourself",
                    "update my flatpaks when I'm away",
                ],
            ),
            Part::CleanUp => (
                t!("menu.clean_up_after"),
                t!("menu_more.clean_up"),
                [
                    "never clean up after updates",
                    "ask me before you clean up after updates",
                    "clean up after updates when I'm away",
                ],
            ),
            Part::Firmware => (
                t!("menu.firmware"),
                t!("menu_more.firmware"),
                [
                    "never update the firmware",
                    "ask me about firmware updates",
                    "",
                ],
            ),
        };
        let choices = [
            (t!("menu.never"), says[0]),
            (t!("menu.ask_me_each_time"), says[1]),
            (t!("menu.when_im_away"), says[2]),
        ];
        let choices = if says[2].is_empty() {
            &choices[..2]
        } else {
            &choices[..]
        };
        let row = pick(label, choices, self.is_set(part, there).map(place)).more(more);
        match part == Part::Snaps && !there.held {
            true => row.about(t!("menu.ubuntu_does_it")),
            false => row,
        }
    }

    /// What brings things back after something went wrong.
    fn safety_copies(&self) -> Vec<Row> {
        let set = &self.settings;
        let mut rows = Vec::new();
        let snapshots = self.snapshot_state();
        if snapshots.helper {
            let mut row = pick(
                t!("menu.snapshots"),
                &[
                    (
                        t!("menu.never"),
                        "stop backing up the system before updates",
                    ),
                    (
                        t!("menu.before_every_update"),
                        "back up the system before every update",
                    ),
                ],
                Some(usize::from(snapshots.on)),
            )
            .more(t!("menu_more.snapshots"));
            // Nobody should feel safe while nothing makes one.
            if snapshots.on && !snapshots.can() {
                row.about = Some(t!("menu.needs_timeshift").to_string());
                row.beside = Some(Choice {
                    label: t!("menu.get_it").to_string(),
                    say: "back up the system before every update".to_string(),
                });
            }
            rows.push(row);
        }
        // Only where there was one. Without another drive nobody is nagged.
        if set.paco.backs_up || stores::at("backup").exists() {
            rows.push(
                pick(
                    t!("menu.backup"),
                    &[
                        (t!("menu.never"), "stop backing up by yourself"),
                        (
                            t!("menu.when_the_drive_is_here"),
                            "back up by yourself when the drive is here",
                        ),
                    ],
                    Some(usize::from(set.paco.backs_up)),
                )
                .more(t!("menu_more.backup")),
            );
        }
        rows
    }

    pub fn menu(&self) -> Menu {
        let look = Theme::load();
        let looks: Vec<(String, String)> = theme::names()
            .iter()
            .map(|name| {
                let say = format!("use the {} look", name.to_lowercase());
                (name.to_string(), say)
            })
            .collect();
        let looks: Vec<(&str, &str)> = looks
            .iter()
            .map(|(name, say)| (name.as_str(), say.as_str()))
            .collect();
        let at = theme::names().iter().position(|name| *name == look.name);
        const SIZES: [(f32, &str, &str); 5] = [
            (0.85, "85%", "smart terminal text size 85%"),
            (1.0, "100%", "smart terminal text size 100%"),
            (1.15, "115%", "smart terminal text size 115%"),
            (1.3, "130%", "smart terminal text size 130%"),
            (1.6, "160%", "smart terminal text size 160%"),
        ];
        let sizes = SIZES.map(|(_, label, say)| (label, say));
        let size = SIZES
            .iter()
            .position(|(s, _, _)| (s - look.size).abs() < 0.01);
        let looks = vec![
            pick(t!("menu.colors"), &looks, at),
            // Ctrl and the wheel also stop between these.
            pick(
                &match size {
                    Some(_) => t!("menu.text_size").to_string(),
                    None => t!(
                        "menu.text_size_is",
                        size = format!("{:.0}", look.size * 100.0)
                    ),
                },
                &sizes,
                size,
            ),
            switch(
                t!("menu.his_bubble"),
                "take the bubble off paco",
                "put the bubble back around paco",
                look.his_bubble,
            ),
            switch(
                t!("menu.your_bubble"),
                "take my bubble off",
                "put my bubble back",
                look.your_bubble,
            ),
            switch(
                t!("menu.follows"),
                super::dress::DONT_FOLLOW,
                super::dress::FOLLOW,
                look.follows,
            )
            .more(t!("menu_more.follows")),
        ];
        let kept = self.look_up("gsettings list-recursively org.talkos.desktop 2>/dev/null");
        let desktop = pieces::now(&|c| self.look_up(c));
        let sits = Window::read(&kept.stdout).section(desktop.dock, desktop.opposite);
        let there = self.what_gets_updated();
        let mut permission = vec![
            section(t!("menu.without_asking_first"), self.without_asking()),
            section(t!("permissions.bash"), self.about_bash()),
            section(t!("menu.when_im_away_he_does"), self.what_gets_newer(there)),
            section(t!("menu.safety_copies"), self.safety_copies()),
        ];
        permission.retain(|part| !part.rows.is_empty());
        // Behind a line that is only there when there is more than one.
        let each: Vec<Row> = [UPDATES.as_slice(), &[Part::Firmware]]
            .concat()
            .into_iter()
            .filter(|part| there.has(*part))
            .map(|part| self.row_of(part, there))
            .collect();
        let (in_the_bar, icons) = the_computer(&|command| self.look_up(command), &|_| true)
            .into_iter()
            .partition(|icon| look.beside(icon.picture.corner()).is_some());
        let mut tabs = vec![
            tab("chats", t!("menu.chats"), self.chats_to_open()),
            tab(
                "paco",
                t!("menu.paco"),
                vec![
                    section("", self.about_paco()),
                    section(t!("shape.how_answers_look"), self.how_answers_look()),
                ],
            ),
            tab("look", t!("menu.look"), vec![section("", looks), sits]),
            tab(
                "terminal",
                t!("menu.terminal"),
                vec![section("", self.about_commands())],
            ),
            Tab {
                note: Some(t!("permissions.in_control").to_string()),
                ..tab("permission", t!("menu.permission"), permission)
            },
            tab(
                "privacy",
                t!("menu.privacy"),
                vec![
                    section("", self.about_privacy()),
                    self.section_for_the_web(),
                ],
            ),
            self.tools_tab(),
            Tab {
                leads: Some("open settings".to_string()),
                ..tab("os", t!("menu.os_settings"), Vec::new())
            },
            Tab {
                inside: Some("privacy".to_string()),
                ..tab(
                    FOLDERS,
                    t!("menu.inside_your_files"),
                    self.folders_he_reads(),
                )
            },
            Tab {
                inside: Some("privacy".to_string()),
                note: Some(t!("how_you_talk.note").to_string()),
                ..tab(
                    how_they_talk::PAGE,
                    t!("how_you_talk.title"),
                    self.page_of_how_they_talk(),
                )
            },
            Tab {
                inside: Some("privacy".to_string()),
                note: Some(t!("went_wrong.note").to_string()),
                ..tab(
                    frustrated::PAGE,
                    t!("went_wrong.title"),
                    self.page_of_what_went_wrong(),
                )
            },
        ];
        tabs.extend(Page::ALL.map(Page::tab));
        // The names of the tabs stand first, and the pages behind them after.
        tabs.extend(tools_tab::pages());
        let mut skills = tools_tab::skills();
        let pages = skills.split_off(1);
        let at = tabs.iter().position(|tab| tab.name == tools_tab::TOOLS);
        tabs.splice(at.unwrap_or(0)..at.unwrap_or(0), skills);
        tabs.extend(pages);
        tabs.push(Tab {
            inside: Some("permission".to_string()),
            note: Some(self.what_always_means().to_string()),
            ..tab(
                permissions::ALWAYS,
                t!("permissions.always_allowed"),
                self.list_of_always(),
            )
        });
        if each.len() > 1 {
            tabs.push(Tab {
                inside: Some("permission".to_string()),
                ..tab(EACH, t!("menu.updates"), vec![section("", each)])
            });
        }
        Menu {
            icons,
            in_the_bar,
            tabs,
            help: self.help_menu(),
        }
    }

    /// The window opens it, there. Anyone else gets to know where it is.
    pub(super) fn show_the_menu(&self, wanted: &Wanted) -> Reply {
        let menu = self.menu();
        let found = has_it(&menu, &wanted.about);
        let name = found.or(wanted.tab.map(str::to_string)).unwrap_or_default();
        let title = menu.tabs.iter().find(|tab| tab.name == name);
        let mut reply = Reply::say(match title {
            Some(tab) => t!("menu.its_under", tab = tab.title),
            None => t!("menu.its_behind_the_time").to_string(),
        });
        reply.menu = Some(name);
        reply
    }

    /// Picked in the menu. It is no part of the chat, and does the same as
    /// saying it there.
    pub fn picked_in_the_menu(
        &mut self,
        session: &mut Session,
        say: &str,
        progress: OnProgress,
    ) -> Reply {
        self.by_menu = true;
        self.was_picked = true;
        let reply = self.handle(session, say, progress);
        self.by_menu = false;
        self.was_picked = false;
        reply
    }

    /// Pressed in the settings window, with an answer for the chat: a chat to
    /// open, or all of them. What is written on a button needs nobody to read
    /// it, so it never goes to the AI.
    pub fn pressed_in_the_menu(
        &mut self,
        session: &mut Session,
        say: &str,
        progress: OnProgress,
    ) -> Reply {
        self.by_a_press = true;
        self.was_picked = true;
        let reply = self.handle(session, say, progress);
        self.by_a_press = false;
        self.was_picked = false;
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only what does something the way he is now. The dock is theirs either
    /// way.
    #[test]
    fn the_page_goes_with_the_way_he_is() {
        let labels = |own: &str| -> Vec<String> {
            let kept = format!(
                "org.talkos.desktop own-desktop '{own}'\n\
                 org.talkos.desktop window-place 'top'\n\
                 org.talkos.desktop height-share 0.6"
            );
            let page = Window::read(&kept).section(Some((true, Side::Bottom)), false);
            let bar = page
                .rows
                .iter()
                .find(|row| row.label == "Task bar")
                .unwrap();
            assert_eq!(bar.choices[bar.now.unwrap()].label, "Bottom");
            assert_eq!(bar.choices.len(), if own == "own" { 4 } else { 5 });
            page.rows.iter().map(|row| row.label.clone()).collect()
        };
        assert_eq!(
            labels("own"),
            [
                "Paco has",
                "The web has its own desktop",
                "Take me to what opens",
                "The same bar on every desktop",
                "Task bar",
                "Keep an empty desktop ready"
            ]
        );
        assert!(labels("window").contains(&"Its size".to_string()));
    }

    #[test]
    fn reads_where_the_window_is() {
        let at = Window::read(
            "org.talkos.desktop window-place 'top'\n\
             org.talkos.desktop height-share 0.59999999999999998\n\
             org.talkos.desktop width-share 0.5\n\
             org.talkos.desktop window-above false\n",
        );
        assert_eq!((at.side, at.size(), at.above), (Some(0), Some(1), false));
        // Pulled to somewhere in between, which is none of the three.
        let pulled = Window::read(
            "org.talkos.desktop window-place 'left'\norg.talkos.desktop width-share 0.4\n",
        );
        assert_eq!((pulled.side, pulled.size()), (Some(1), None));
        let half = Window::read(
            "org.talkos.desktop window-place 'right'\norg.talkos.desktop width-share 0.5\n",
        );
        assert_eq!(half.size(), Some(1));
        // Without the desktop part there is nothing to show as set.
        assert_eq!(Window::read("").side, None);
    }

    #[test]
    fn the_network_and_the_battery_in_a_few_words() {
        for (listed, says) in [
            (
                "wifi:connected:Orchard\nloopback:connected (externally):lo\n==\nfull\n",
                "Orchard",
            ),
            (
                "ethernet:connected:Wired connection 1\n==\nlimited\n",
                "Cable, no internet",
            ),
            ("wifi:disconnected:\n==\nnone\n", "Not connected"),
            ("", "Not connected"),
        ] {
            assert_eq!(network_in_words(listed), says, "{listed}");
            let offline = says.contains("ot connected") || says.contains("no internet");
            let picture = network_picture(listed);
            assert_eq!(picture == Picture::Offline, offline, "{listed} {picture:?}");
        }
        assert_eq!(battery_in_words(""), None);
        let says = battery_in_words("83\nDischarging\n").unwrap();
        assert!(says.contains("83%") && !says.contains("charging"), "{says}");
    }

    fn right_of(all: &str) -> (usize, Vec<String>) {
        let mut wrong = Vec::new();
        let tabs = |name: &str, title: &str, label: &str| {
            tab(
                name,
                title,
                vec![section("", vec![row(label, Kind::Link, &[], None)])],
            )
        };
        let menu = Menu {
            help: Vec::new(),
            in_the_bar: Vec::new(),
            icons: Vec::new(),
            tabs: vec![
                tabs("paco", "Paco", "Volume of his voice"),
                tabs("paco", "Paco", "Mic button"),
                tabs("look", "Look", "Colors"),
                tabs("look", "Look", "Text size"),
                tabs("terminal", "Smart Terminal", "When I mistype a command"),
                tabs("terminal", "Smart Terminal", "Typos"),
                tabs("permission", "Permission", "Snapshots of the system"),
            ],
        };
        for line in all.lines() {
            let (text, wanted) = line.split_once('\t').unwrap();
            let got = understand(text).map_or("-".to_string(), |wish| {
                let tab = has_it(&menu, &wish.about).or(wish.tab.map(str::to_string));
                tab.unwrap_or("any".to_string())
            });
            if got != wanted {
                wrong.push(format!("{text}: {got}, not {wanted}"));
            }
        }
        (all.lines().count(), wrong)
    }

    #[test]
    fn it_is_asked_for_in_many_ways() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/menu.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them, and never looked at one by one.
    #[test]
    fn ways_to_say_it_that_nobody_looked_at() {
        let (many, wrong) = right_of(include_str!("../../../tests/people/menu_unseen.tsv"));
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 4 <= many, "only {} right", many - wrong.len());
    }

    #[test]
    fn any_number_of_commands_has_its_place_on_the_slider() {
        for keep in [Keep::Newest(500), Keep::Newest(730), Keep::NoLimit] {
            let row = commands_to_keep(keep);
            let now = &row.choices[row.now.unwrap()];
            assert_eq!(now.say, keep_in_words(keep));
        }
    }
}
