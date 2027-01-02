//! The menu behind the time. In its corner stands how the computer is, as small
//! pictures, and under them every setting: one part at a time, and a press to
//! change it. What there is comes from the service.

use iced::widget::button::{self};
use iced::widget::{
    column, container, mouse_area, row, scrollable, slider, space, stack, text_input, tooltip,
    Column, Row,
};
use iced::{border, mouse, Background, Color, Element, Fill, Padding, Shrink, Size};
use talkos_core::core::theme::Corner;
use talkos_core::t;

use talkos_core::core::assistant::asked_there::Here;
use talkos_core::core::assistant::menu::{
    Icon, Kind, Menu, Picture, Row as Setting, Section, Tab, CHATS,
};
use talkos_core::core::assistant::reply::Reply;
use talkos_core::core::assistant::your_boxes::{EVERYTHING, HOW_MANY, LOCKED, TICKED};

use super::aloud::{self, button, Is};
use super::look::{self, text};
use super::more::more;
use super::{pictures, Message};

const WIDE: f32 = 760.0;
/// What the pieces are high, to know how big the window has to be.
const HEAD: f32 = 42.0;
const TABS: f32 = 40.0;
const INSIDE: f32 = 14.0;
const ROW: f32 = 26.0;
const BETWEEN_ROWS: f32 = 6.0;
const BETWEEN_SECTIONS: f32 = 14.0;
/// What has a slider or words in it.
const BROAD: f32 = 340.0;
/// To begin with. The desktop makes it as high as there is room.
const HIGH: f32 = 640.0;

/// Where the keys are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum At {
    /// On the row of names, where left and right go to the next part.
    #[default]
    Tabs,
    /// On one of the small pictures.
    Icon(usize),
    /// In what dropped down from it: which line, and which of its choices.
    Down(usize, usize),
    /// On a setting of the part in sight, and which of its choices.
    Row(usize, usize),
    /// On the small "i" of a setting.
    More(usize),
    /// On a button of the answer that is in sight, 0 being the way back.
    Page(usize),
    /// In the line at the bottom, and the setting they came from.
    Ask(Option<usize>),
}

/// Which slider is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slid {
    Volume,
    Row(usize),
}

/// What Enter does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Does {
    Nothing,
    /// Change something.
    Pick(String),
    /// Bring an answer, and show it here.
    Show(String),
    /// Say it in the chat, which is behind the menu.
    Say(String),
    /// Nothing but words, for someone who hears the window.
    Tell(String),
    /// Leave for something else.
    Leave(String),
    /// Put it into the line, for them to change or send.
    Write(String),
    /// Send what is in the line at the bottom.
    Ask,
    /// Close what was shown here. True when it still waits for a yes.
    Back(bool),
}

/// The menu while it is open.
#[derive(Debug, Clone, Default)]
pub struct Open {
    pub menu: Menu,
    /// The part in sight.
    tab: usize,
    pub at: At,
    /// The picture whose things are down.
    pub down: Option<usize>,
    /// Where that picture can go, after a press with the right button.
    places: Option<Icon>,
    /// F1 opened it.
    pub helps: bool,
    /// Only this picture's things, under where it stands in the bar.
    pub alone: Option<Corner>,
    /// What is in the line at the bottom.
    pub asks_here: String,
    /// What came back when it wasn't just done.
    pub says: Option<String>,
    /// An answer or a question that is read right here.
    pub page: Option<Box<Reply>>,
    /// The commands behind it are open.
    pub shows_all: bool,
    /// The slider while it is held: which one, and where.
    pub held: Option<(Slid, usize)>,
    /// It was let go there, and the computer hasn't answered yet.
    let_go: bool,
    /// The setting that is explained.
    explains: Option<usize>,
    /// Boxes to tick that aren't as they came, by their words.
    flipped: std::collections::HashSet<String>,
    /// What a touchpad moved over the volume, until it is a whole step.
    moved: f32,
    /// How often they asked for older chats since they came to this page.
    older: usize,
}

impl Open {
    pub fn new(menu: Menu, tab: &str) -> Self {
        let mut open = Self {
            menu,
            ..Self::default()
        };
        open.to(tab);
        open
    }

    /// The other menu: Help and About.
    pub fn help(menu: Menu, tab: &str) -> Self {
        let mut open = Self {
            helps: true,
            ..Self::default()
        };
        open.take(menu);
        open.to(tab);
        open
    }

    /// What a picture in the bar has, or where it can go, and nothing else.
    pub fn alone(icon: Icon, places: bool) -> Self {
        let corner = icon.picture.corner();
        let mut open = Self {
            menu: Menu {
                icons: vec![icon],
                ..Menu::default()
            },
            alone: Some(corner),
            down: Some(0),
            at: At::Down(0, 0),
            ..Self::default()
        };
        if places {
            open.ask_where(0);
        }
        open
    }

    /// The computer answered, and a slider shows again how it is. One that is
    /// held by now stays under the pointer.
    pub fn answered(&mut self) {
        if std::mem::take(&mut self.let_go) {
            self.held = None;
        }
    }

    /// How everything is now.
    pub fn take(&mut self, menu: Menu) {
        self.menu = match self.alone {
            None if self.helps => Menu {
                tabs: menu.help,
                ..Menu::default()
            },
            None => menu,
            Some(corner) => Menu {
                icons: menu
                    .in_the_bar
                    .into_iter()
                    .chain(menu.icons)
                    .filter(|icon| icon.picture.corner() == corner)
                    .take(1)
                    .collect(),
                ..Menu::default()
            },
        };
    }

    /// Whether something here stays of use after a press, like a slider.
    pub fn goes_on(&self) -> bool {
        self.alone.is_none() || self.below().iter().any(|row| row.kind == Kind::Slide)
    }

    /// Show the part with this name, if there is one with something in it.
    pub fn to(&mut self, name: &str) {
        let fits = |tab: &Tab| tab.name == name && tab.leads.is_none();
        if let Some(tab) = self.menu.tabs.iter().position(fits) {
            self.show(tab);
        }
    }

    pub fn show(&mut self, tab: usize) {
        // Ticks are for this time only. Coming back starts over.
        self.flipped.clear();
        self.older = 0;
        self.tab = tab.min(self.menu.tabs.len().saturating_sub(1));
        self.explains = None;
        self.at = At::Tabs;
        self.down = None;
        self.says = None;
        self.page = None;
    }

    /// Show an answer, or a question with its buttons.
    pub fn read(&mut self, reply: Reply) {
        self.down = None;
        self.says = None;
        // On the first button, unless that would be a yes in passing.
        self.at = At::Page(usize::from(!reply.asks && !reply.choices.is_empty()));
        self.page = Some(Box::new(reply));
        self.shows_all = false;
    }

    /// Whether a question here waits for a yes.
    pub fn asks(&self) -> bool {
        self.page.as_ref().is_some_and(|page| page.asks)
    }

    /// The name above that belongs to what is in sight.
    fn named(&self) -> usize {
        let outer = self.part().and_then(|tab| tab.inside.as_deref());
        let at = |name: &str| self.menu.tabs.iter().position(|tab| tab.name == name);
        outer.and_then(at).unwrap_or(self.tab)
    }

    /// One step back: from an answer to the settings, or from a page to the
    /// tab that it belongs to.
    pub fn back(&mut self) -> Does {
        if let Some(page) = self.page.take() {
            self.at = At::Tabs;
            if self.alone.is_some() {
                (self.down, self.at) = (Some(0), At::Down(0, 0));
            }
            return Does::Back(page.asks);
        }
        if self.named() != self.tab {
            self.show(self.named());
        }
        Does::Nothing
    }

    /// The names that stand above.
    fn above(&self) -> usize {
        let above = |tab: &&Tab| tab.inside.is_none();
        self.menu.tabs.iter().take_while(above).count()
    }

    /// The tab in sight, also when a page of it is open.
    pub fn name(&self) -> &str {
        self.menu.tabs.get(self.named()).map_or("", |tab| &tab.name)
    }

    fn part(&self) -> Option<&Tab> {
        self.menu.tabs.get(self.tab)
    }

    /// Where a press on this name goes when there is nothing under it.
    pub fn leads(&self, tab: usize) -> Option<&str> {
        self.menu.tabs.get(tab)?.leads.as_deref()
    }

    fn rows(&self) -> impl Iterator<Item = &Setting> {
        let sections = self.part().into_iter().flat_map(|tab| &tab.sections);
        sections.flat_map(|section| self.in_sight(section))
    }

    /// The rows of a section without the chats that they haven't asked for yet.
    /// "Older chats" goes with the last of those.
    fn in_sight<'a>(&self, section: &'a Section) -> impl Iterator<Item = &'a Setting> {
        let most = CHATS * (self.older + 1);
        let chats = section.rows.iter().filter(|row| row.kind == Kind::Chat);
        let has_more = chats.count() > most;
        let rows = section.rows.iter().enumerate();
        let rows = rows.filter(move |(nth, row)| match row.kind {
            Kind::Chat => *nth < most,
            Kind::More => has_more,
            _ => true,
        });
        rows.map(|(_, row)| row)
    }

    /// Makes the list of chats longer. The keys stay where they are, which is
    /// the first of the new ones.
    pub fn shows_older(&mut self) {
        self.older += 1;
    }

    /// What is down: the things of a picture, or the places for it.
    fn dropped(&self) -> Option<&Icon> {
        let icon = self.down.and_then(|icon| self.menu.icons.get(icon))?;
        Some(self.places.as_ref().unwrap_or(icon))
    }

    /// The boxes of this page, without what only says how: "--locked".
    fn ticks(&self) -> impl Iterator<Item = &str> {
        let ticks = self.rows().filter(|row| row.kind == Kind::Tick);
        let words = ticks.filter_map(|row| Some(row.choices.first()?.say.as_str()));
        words.filter(|word| !word.starts_with("--") && *word != EVERYTHING)
    }

    fn is_ticked(&self, word: &str) -> bool {
        if word == EVERYTHING {
            return self.ticks().all(|word| self.is_ticked(word));
        }
        let is = |row: &&Setting| row.choices.first().is_some_and(|one| one.say == word);
        let came = self.rows().filter(|row| row.kind == Kind::Tick).find(is);
        came.is_some_and(|row| row.now == Some(1)) != self.flipped.contains(word)
    }

    /// Put a tick there, or take it away. The one for all of them does that to
    /// each.
    pub fn tick(&mut self, word: &str) {
        let (words, to) = match word == EVERYTHING {
            true => (
                self.ticks().map(str::to_string).collect(),
                !self.is_ticked(EVERYTHING),
            ),
            false => (vec![word.to_string()], !self.is_ticked(word)),
        };
        for word in words {
            if self.is_ticked(&word) != to && !self.flipped.remove(&word) {
                self.flipped.insert(word);
            }
        }
    }

    /// The button under them: what it says, and the line that it runs. There is
    /// none while nothing is ticked.
    fn do_ticked(&self, button: &Setting) -> (String, Option<String>) {
        let ticked: Vec<&str> = self.ticks().filter(|word| self.is_ticked(word)).collect();
        let which = match ticked.len() {
            1 => 0,
            0 => 2,
            _ => 1,
        };
        let Some(choice) = button.choices.get(which) else {
            return (String::new(), None);
        };
        let mut words = match self.is_ticked(EVERYTHING) {
            true => vec![EVERYTHING],
            false => ticked.clone(),
        };
        words.extend(self.is_ticked(LOCKED).then_some(LOCKED));
        let label = choice.label.replace(HOW_MANY, &ticked.len().to_string());
        let line = choice.say.replace(TICKED, &words.join(" "));
        (label, (!ticked.is_empty()).then_some(line))
    }

    /// Which of the pictures shows this, however it is now.
    #[cfg(test)]
    fn number_of(&self, corner: Corner) -> Option<usize> {
        let is = |icon: &Icon| icon.picture.corner() == corner;
        self.menu.icons.iter().position(is)
    }

    /// Ask where a picture should stand.
    pub fn ask_where(&mut self, icon: usize) {
        let Some(asked) = self.menu.icons.get(icon) else {
            return;
        };
        self.page = None;
        self.says = None;
        self.places = Some(Icon {
            title: t!("beside_time.where_it_stands").to_string(),
            rows: asked.places.clone(),
            ..asked.clone()
        });
        self.down = Some(icon);
        self.at = At::Down(0, 0);
    }

    /// It went there, so there is nothing left to choose.
    pub fn it_went(&mut self) {
        if self.places.take().is_some() {
            self.down = None;
        }
    }

    fn below(&self) -> &[Setting] {
        self.dropped().map_or(&[], |icon| &icon.rows)
    }

    fn row(&self) -> Option<(&Setting, usize)> {
        match self.at {
            At::Row(row, choice) => Some((self.rows().nth(row)?, choice)),
            At::Down(row, choice) => Some((self.below().get(row)?, choice)),
            At::Tabs | At::Icon(_) | At::Page(_) | At::More(_) | At::Ask(_) => None,
        }
    }

    /// The "i" of a setting: what it says comes, or goes again. Gives back the
    /// words, for someone who hears them.
    pub fn explain(&mut self, row: usize) -> Option<String> {
        self.explains = (self.explains != Some(row)).then_some(row);
        self.rows().nth(self.explains?)?.more.clone()
    }

    /// A press anywhere else puts it away, and only that one: the press may
    /// just have opened the next.
    pub fn no_more(&mut self, row: usize) {
        self.explains = self.explains.filter(|open| *open != row);
    }

    /// Press a picture: what it does at once, or its things drop down.
    pub fn press(&mut self, icon: usize) -> Does {
        self.says = None;
        self.page = None;
        self.places = None;
        let Some(pressed) = self.menu.icons.get(icon) else {
            return Does::Nothing;
        };
        if let Some(say) = &pressed.press {
            self.down = None;
            return Does::Pick(say.clone());
        }
        self.down = (self.down != Some(icon)).then_some(icon);
        Does::Nothing
    }

    /// Up and down go from the pictures to the names and on to the settings.
    pub fn step(&mut self, down: bool) {
        let now = |row: Option<&Setting>| row.and_then(|row| row.now).unwrap_or(0);
        let count = self.rows().count();
        if let Some(page) = &self.page {
            let last = page.choices.len();
            self.at = match (self.at, down) {
                (At::Page(at), true) => At::Page((at + 1).min(last)),
                (At::Page(at), false) => At::Page(at.saturating_sub(1)),
                _ => At::Page(0),
            };
            return;
        }
        self.explains = None;
        if let At::More(row) = self.at {
            self.at = At::Row(row, 0);
        }
        self.at = match (self.at, down) {
            (At::Icon(icon), true) if self.down == Some(icon) => {
                At::Down(0, now(self.below().first()))
            }
            (At::Icon(_), true) => At::Tabs,
            (At::Icon(icon), false) => At::Icon(icon),
            (At::Down(row, _), true) => {
                let next = (row + 1).min(self.below().len().saturating_sub(1));
                At::Down(next, now(self.below().get(next)))
            }
            (At::Down(0, on), false) if self.alone.is_some() => At::Down(0, on),
            (At::Down(0, _), false) => At::Icon(self.down.unwrap_or(0)),
            (At::Down(row, _), false) => At::Down(row - 1, now(self.below().get(row - 1))),
            (At::Ask(Some(row)), _) => At::Row(row, now(self.rows().nth(row))),
            (At::Ask(None), _) => At::Tabs,
            (At::Tabs | At::Page(_), false) => At::Icon(0),
            (At::Tabs | At::Page(_), true) if count == 0 => At::Tabs,
            (At::Tabs | At::Page(_), true) => At::Row(0, now(self.rows().next())),
            (At::Row(0, _), false) => At::Tabs,
            (At::Row(row, _) | At::More(row), _) => {
                let next = match down {
                    true => (row + 1).min(count.saturating_sub(1)),
                    false => row - 1,
                };
                At::Row(next, now(self.rows().nth(next)))
            }
        };
        if matches!(self.at, At::Tabs | At::Row(..)) {
            self.down = None;
        }
    }

    /// Left and right go to the next name or picture, or along the choices.
    pub fn along(&mut self, right: bool) {
        let beside = |at: usize, count: usize| match right {
            true => (at + 1).min(count.saturating_sub(1)),
            false => at.saturating_sub(1),
        };
        match self.at {
            At::Tabs => self.show(beside(self.named(), self.above())),
            At::Page(_) => self.step(right),
            At::Ask(_) => {}
            At::Icon(icon) => {
                self.down = None;
                self.at = At::Icon(beside(icon, self.menu.icons.len()));
            }
            At::More(row) => {
                self.explains = None;
                self.at = At::Row(row, 0);
            }
            // The "i" stands before the choices.
            At::Row(row, 0) if !right && self.rows().nth(row).is_some_and(|r| r.more.is_some()) => {
                self.at = At::More(row);
            }
            At::Row(row, choice) => {
                let count = self.row().map_or(0, |(row, _)| buttons_of(row));
                self.at = At::Row(row, beside(choice, count));
            }
            At::Down(row, choice) => {
                let count = self.row().map_or(0, |(row, _)| buttons_of(row));
                self.at = At::Down(row, beside(choice, count));
            }
        }
    }

    /// What Enter does where the keys are. A switch goes to its other side.
    pub fn enter(&mut self) -> Does {
        match self.at {
            At::Tabs => {
                let leads = self.leads(self.tab).map(str::to_string);
                return leads.map_or(Does::Nothing, Does::Leave);
            }
            At::Ask(_) => return Does::Ask,
            At::Page(0) => return self.back(),
            At::Page(button) => {
                let choice = self.page.as_ref().and_then(|p| p.choices.get(button - 1));
                return choice.map_or(Does::Nothing, |choice| Does::Show(choice.say.clone()));
            }
            At::Icon(icon) => {
                let does = self.press(icon);
                if self.down.is_some() {
                    self.step(true);
                }
                return does;
            }
            At::More(row) => return self.explain(row).map_or(Does::Nothing, Does::Tell),
            At::Down(..) | At::Row(..) => {}
        }
        let Some((row, choice)) = self.row() else {
            return Does::Nothing;
        };
        let choice = match row.kind {
            Kind::Switch if row.now == Some(choice) => 1 - choice,
            _ => choice,
        };
        let Some(say) = row.choices.get(choice).map(|choice| choice.say.clone()) else {
            return Does::Nothing;
        };
        match row.kind {
            Kind::Opens => {
                self.to(&say);
                Does::Nothing
            }
            Kind::Tick => {
                self.tick(&say);
                Does::Nothing
            }
            Kind::DoTicked => {
                let line = self.do_ticked(row).1;
                line.map_or(Does::Nothing, Does::Leave)
            }
            Kind::Chat if choice == 1 => Does::Show(say),
            Kind::Deeds | Kind::Chat => Does::Say(say),
            Kind::More => {
                self.shows_older();
                Does::Nothing
            }
            Kind::Link | Kind::Shows => Does::Show(say),
            Kind::Acts => Does::Pick(say),
            Kind::Try => Does::Write(say),
            Kind::Fact => Does::Nothing,
            Kind::Switch | Kind::Pick | Kind::Slide | Kind::Deed => Does::Pick(say),
        }
    }

    /// They type into the line at the bottom.
    pub fn typed_there(&mut self, text: String) {
        self.asks_here = text;
        self.at = At::Ask(self.here().row);
    }

    /// Whether what they type goes there.
    pub fn is_asking(&self) -> bool {
        matches!(self.at, At::Ask(_))
    }

    /// Which page is open, and the setting they are on or read about.
    pub fn here(&self) -> Here {
        let row = match self.at {
            At::Row(row, _) | At::More(row) => Some(row),
            At::Ask(row) => row,
            _ => self.explains,
        };
        Here {
            tab: self.part().map_or(String::new(), |tab| tab.name.clone()),
            row,
        }
    }

    /// Esc goes one step back first. `None` when there is none left.
    pub fn up(&mut self) -> Option<Does> {
        if self.explains.take().is_some() {
            return Some(Does::Nothing);
        }
        if self.alone.is_some() {
            return self.page.is_some().then(|| self.back());
        }
        if let At::Down(..) = self.at {
            self.at = At::Icon(self.down.unwrap_or(0));
        }
        self.says = None;
        if self.down.take().is_some() {
            return Some(Does::Nothing);
        }
        (self.page.is_some() || self.named() != self.tab).then(|| self.back())
    }

    fn volume(&self) -> Option<&Setting> {
        let sounds = |icon: &&Icon| matches!(icon.picture, Picture::Sound(_) | Picture::SoundOff);
        self.menu.icons.iter().find(sounds)?.rows.first()
    }

    /// The wheel over the volume: so many lines up or down. True when that
    /// moved it.
    pub fn scroll_the_volume(&mut self, lines: f32) -> bool {
        self.moved += lines;
        #[allow(clippy::cast_possible_truncation)]
        let steps = self.moved.trunc() as isize;
        let held = self.held.filter(|(which, _)| *which == Slid::Volume);
        let Some(volume) = self.volume().filter(|_| steps != 0) else {
            return false;
        };
        let last = volume.choices.len().saturating_sub(1);
        let now = held.map(|(_, at)| at).or(volume.now).unwrap_or(0);
        self.hold(Slid::Volume, now.saturating_add_signed(steps).min(last));
        self.moved = self.moved.fract();
        true
    }

    /// The slider follows the pointer.
    pub fn hold(&mut self, which: Slid, at: usize) {
        self.held = Some((which, at));
        self.let_go = false;
    }

    /// What the slider was let go at, once. It is said also when it seems to
    /// be there already: something else may have moved it meanwhile.
    pub fn slid(&mut self) -> Option<String> {
        if std::mem::replace(&mut self.let_go, true) {
            return None;
        }
        let (which, held) = self.held?;
        let row = match which {
            Slid::Volume => self.volume()?,
            Slid::Row(row) => self.rows().nth(row)?,
        };
        row.choices.get(held).map(|c| c.say.clone())
    }

    /// All the room there is, the same for every part, so that nothing jumps
    /// from one to the next. Empty space is better than something to scroll,
    /// and the desktop knows how much there is under the time.
    pub fn size(&self) -> Size {
        if self.alone.is_some() {
            return self.small();
        }
        Size::new(WIDE, HIGH)
    }

    #[allow(clippy::cast_precision_loss)]
    fn small(&self) -> Size {
        // Longer words go on in the next line.
        let lines = |words: &str, long: usize| -> f32 {
            let each = words
                .lines()
                .map(|l| l.chars().count().div_ceil(long).max(1));
            each.sum::<usize>() as f32
        };
        if let Some(page) = &self.page {
            let details = page
                .details
                .as_deref()
                .map_or(0.0, |d| lines(d, 44) * 17.0 + 34.0);
            let buttons = lines(&"x".repeat(self.wide_buttons(page)), 42) * 38.0;
            let high = 90.0 + lines(&page.text, 40) * 20.0 + details + buttons;
            return Size::new(BROAD, high.clamp(150.0, 420.0));
        }
        let rows = self.below();
        let each = rows.iter().map(|row| match row.kind {
            Kind::Deed => 32.0,
            _ => 40.0,
        });
        let title = self.dropped().is_some_and(|icon| !icon.title.is_empty());
        let says = self
            .says
            .as_deref()
            .map_or(0.0, |says| lines(says, 34) * 16.0 + 14.0);
        let high = each.sum::<f32>() + if title { 26.0 } else { 0.0 } + says + 16.0;
        Size::new(self.narrow(), high.max(48.0))
    }

    fn narrow(&self) -> f32 {
        match self.below().iter().any(|row| row.kind == Kind::Slide) {
            true => BROAD,
            false => 250.0,
        }
    }

    fn wide_buttons(&self, page: &Reply) -> usize {
        page.choices
            .iter()
            .map(|c| c.label.chars().count() + 5)
            .sum()
    }

    /// Only what one picture has.
    fn view_alone<'a>(&'a self, asks: Option<Element<'a, Message>>) -> Element<'a, Message> {
        let inside: Element<'a, Message> = match (asks, &self.page, self.dropped()) {
            (Some(asks), _, _) => container(asks).padding(14).into(),
            (_, Some(page), _) => scrollable(container(self.answer(page)).padding(14)).into(),
            (_, _, Some(icon)) => container(self.lines_of(icon)).padding(7).into(),
            _ => space().into(),
        };
        container(inside)
            .width(Fill)
            .height(Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(look::inset())),
                border: border::width(1).color(look::line()),
                ..container::Style::default()
            })
            .into()
    }

    /// `asks` is a line to type in, for a password or a key.
    pub fn view<'a>(
        &'a self,
        date: String,
        asks: Option<Element<'a, Message>>,
        no_x: bool,
    ) -> Element<'a, Message> {
        if self.alone.is_some() {
            return self.view_alone(asks);
        }
        let note = self.part().and_then(|tab| tab.note.as_deref());
        let note = note.map(|note| text(look::word(note)).size(13).color(look::faint()));
        let mut sections = Column::new().push(note).spacing(BETWEEN_SECTIONS);
        let mut number = 0;
        // What the ticks are for stays in sight, however long the list is.
        let mut under_them = None;
        for section in self.part().into_iter().flat_map(|tab| &tab.sections) {
            let title = (!section.title.is_empty()).then(|| {
                text(look::word(&section.title))
                    .size(12)
                    .color(look::accent())
            });
            let mut rows = Column::new().push(title).spacing(BETWEEN_ROWS);
            for setting in self.in_sight(section) {
                let at = match self.at {
                    At::Row(row, choice) if row == number => Some(choice),
                    _ => None,
                };
                let drawn = self.setting(setting, Slid::Row(number), at);
                number += 1;
                match setting.kind {
                    Kind::DoTicked => under_them = Some(drawn),
                    _ => rows = rows.push(drawn),
                }
            }
            if section.rows.iter().any(|row| row.kind != Kind::DoTicked) {
                sections = sections.push(rows);
            }
        }
        if self.leads(self.tab).is_some() {
            sections = sections.push(
                text(t!("window_menu.enter_opens_them"))
                    .size(14)
                    .color(look::faint()),
            );
        }
        if self.named() != self.tab {
            // A page that begins with no words of its own says which one it is.
            let part = self.part();
            let bare = |tab: &&Tab| tab.sections.first().is_some_and(|s| s.title.is_empty());
            let title = part
                .filter(bare)
                .map(|tab| text(look::word(&tab.title)).size(16).color(look::accent()));
            let top = row![self.way_back(false)].push(title);
            let top = top.spacing(14).align_y(iced::Center);
            sections = column![top, sections].spacing(BETWEEN_SECTIONS);
        }
        if let Some(page) = &self.page {
            sections = self.answer(page);
        }
        let types_elsewhere = asks.is_some();
        if let Some(asks) = asks {
            sections = column![asks];
        }
        let under_them = under_them.filter(|_| self.page.is_none() && !types_elsewhere);
        let under_them =
            under_them.map(|drawn| container(drawn).padding(Padding::from([10, 22]).bottom(12)));
        let line_here = (!types_elsewhere).then(|| self.line_here());
        // What was said belongs where it was asked for.
        let says = self.says.as_deref().filter(|_| self.down.is_none());
        let says = says.map(|says| {
            let says = text(look::word(says)).size(14).color(look::ink());
            // A long one leaves room for what it is about.
            container(scrollable(container(says).width(Fill))).max_height(130)
        });
        let inside = column![
            self.head(date, no_x),
            line(),
            self.names(),
            line(),
            scrollable(container(sections).padding(Padding::from([INSIDE, 22.0])))
                .width(Fill)
                .height(Fill),
            line(),
        ]
        .push(under_them.map(|drawn| column![drawn, line()]))
        .push(
            container(column![].push(says).push(line_here).spacing(8))
                .padding(Padding::from([10, 14])),
        );
        let card = container(inside)
            .width(Fill)
            .height(Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(look::inset())),
                border: border::width(1).color(look::line()),
                ..container::Style::default()
            });
        let down = self.dropped().map(|icon| self.what_drops_down(icon));
        stack![card].push(down).into()
    }

    /// Whoever doesn't get something asks right there, and stays on the page.
    fn line_here(&self) -> Element<'_, Message> {
        let like = self.part().and_then(|tab| tab.example.as_deref());
        let hint = match like {
            Some(like) => t!("window_menu.or_say_it_like", example = like),
            None => t!("window_menu.ask_here").to_string(),
        };
        let letters = self.asks_here.chars().count();
        let field = text_input(&hint, &self.asks_here)
            .font(look::font())
            .id(super::MENU_ASK)
            .on_input(Message::TypedThere)
            .on_submit(Message::AskThere)
            .size(14)
            .padding(Padding::from([7, 12]))
            .style(|_, status| text_input::Style {
                background: Background::Color(look::field()),
                border: border::rounded(9).width(1).color(match status {
                    text_input::Status::Focused { .. } => look::accent(),
                    _ => look::line(),
                }),
                icon: look::faint(),
                placeholder: look::faint(),
                value: look::ink(),
                selection: look::accent(),
            });
        let name = t!("window_menu.ask_here").to_string();
        let here = matches!(self.at, At::Ask(_));
        aloud::field(
            name,
            self.asks_here.clone(),
            (letters, letters),
            here,
            field,
        )
    }

    fn way_back(&self, here: bool) -> Element<'_, Message> {
        let to = self.menu.tabs.get(self.named());
        let to = to.map_or("", |tab| tab.title.as_str());
        button(text(format!("‹  {to}")).size(13))
            .named(t!("window_aloud.back_to", to = to))
            .here(here)
            .padding(Padding::from([3, 8]))
            .on_press(Message::Back)
            .style(move |_, status| lit_line(here, status))
            .into()
    }

    /// An answer, read here and not in the chat.
    fn answer<'a>(&'a self, page: &'a Reply) -> Column<'a, Message> {
        let mut all = column![
            self.way_back(self.at == At::Page(0)),
            text(look::word(&page.text)).size(15)
        ]
        .spacing(BETWEEN_SECTIONS);
        // Commands that are put away open with a press.
        let away = page
            .all_details
            .as_deref()
            .filter(|_| page.details.is_none());
        if away.is_some() {
            all = all.push(super::behind(self.shows_all, 0));
        }
        let away = away.filter(|_| self.shows_all);
        let details = page.details.as_deref().or(away);
        if let Some(details) = details.filter(|d| !d.trim().is_empty()) {
            all = all.push(
                container(text(details).size(13).color(look::faint()))
                    .width(Fill)
                    .padding(Padding::from([10, 14]))
                    .style(|_| container::Style {
                        background: Some(Background::Color(look::paper())),
                        border: border::rounded(8),
                        ..container::Style::default()
                    }),
            );
        }
        let buttons = page.choices.iter().enumerate().map(|(i, choice)| {
            let here = self.at == At::Page(i + 1);
            let main = i == 0 && page.asks;
            button(text(look::word(&choice.label)).size(13))
                .here(here)
                .padding(Padding::from([5, 12]))
                .on_press(Message::Show(choice.say.clone()))
                .style(move |_, status| ringed(super::choice_style(main, status), here))
                .into()
        });
        all.push(Row::with_children(buttons).spacing(8).wrap())
    }

    /// Right under the time: the date, and how the computer is.
    fn head(&self, date: String, no_x: bool) -> Element<'_, Message> {
        let date = text(date).size(13);
        let date = container(date).center_x(Fill).center_y(Fill);
        let icons = self.menu.icons.iter().enumerate();
        let icons = icons.map(|(number, icon)| self.icon(number, icon));
        let icons = container(Row::with_children(icons).spacing(2))
            .align_right(Fill)
            .center_y(Fill)
            .padding(Padding::from([0, 14]));
        // For whoever looks for one. Esc and a press beside the menu do it too.
        let away = container(
            button(text("×").size(17))
                .named(t!("window_aloud.close"))
                .padding(Padding::from([0, 8]))
                .on_press(Message::CloseSettings)
                .style(|_, status| button::Style {
                    text_color: match status {
                        button::Status::Hovered | button::Status::Pressed => look::ink(),
                        _ => look::faint(),
                    },
                    ..button::Style::default()
                }),
        )
        .center_y(Fill)
        .padding(Padding::from([0, 10]));
        let away = (!no_x).then_some(away);
        stack![date].push(away).push(icons).height(HEAD).into()
    }

    fn icon<'a>(&'a self, number: usize, icon: &'a Icon) -> Element<'a, Message> {
        let held = self.held.filter(|(which, _)| *which == Slid::Volume);
        let sounds = matches!(icon.picture, Picture::Sound(_) | Picture::SoundOff);
        // While it is moved, the picture and the number go along.
        let moved = held.filter(|_| sounds).and_then(|(_, at)| {
            let label = &icon.rows.first()?.choices.get(at)?.label;
            let percent = label.trim_end_matches('%').parse::<u8>().ok()?;
            Some((percent, t!("menu.sound_is", percent = percent)))
        });
        let (picture, about) = match moved {
            Some((percent, about)) => (Picture::Sound(percent), about),
            None => (icon.picture, icon.about.clone()),
        };
        let down = self.down == Some(number);
        let here = self.at == At::Icon(number);
        let press = button(pictures::draw(picture, look::ink()))
            .named(about.as_str())
            .here(here)
            .padding(6)
            .on_press(Message::Icon(number))
            .style(move |_, status| {
                let lit = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: (lit || down).then_some(Background::Color(look::line())),
                    border: border::rounded(15).width(1).color(match here {
                        true => look::accent(),
                        false => Color::TRANSPARENT,
                    }),
                    ..button::Style::default()
                }
            });
        let press: Element<'a, Message> = match sounds {
            true => mouse_area(press)
                .on_scroll(|wheel| {
                    Message::Louder(match wheel {
                        mouse::ScrollDelta::Lines { y, .. } => y,
                        mouse::ScrollDelta::Pixels { y, .. } => y / 24.0,
                    })
                })
                .into(),
            false => press.into(),
        };
        let press: Element<'a, Message> = mouse_area(press)
            .on_right_press(Message::Where(number))
            .into();
        if down {
            return press;
        }
        let about = container(text(about).size(12).color(look::ink()))
            .padding([4, 10])
            .style(|_| raised(8));
        tooltip(press, about, tooltip::Position::Bottom).into()
    }

    /// The names of the parts, all in one line.
    fn names(&self) -> Element<'_, Message> {
        let above = self.menu.tabs.iter().filter(|tab| tab.inside.is_none());
        let names = above.enumerate().map(|(number, tab)| {
            let now = self.named() == number;
            let here = now && self.at == At::Tabs;
            button(text(look::word(&tab.title)).size(14))
                .is(Is::Tab)
                .on(now)
                .here(here)
                .padding(Padding::from([5, 12]))
                .on_press(Message::Tab(number))
                .style(move |_, status| {
                    let lit = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: now.then_some(Background::Color(look::line())),
                        text_color: if now || lit {
                            look::ink()
                        } else {
                            look::faint()
                        },
                        border: border::rounded(8).width(1).color(match here {
                            true => look::accent(),
                            false => Color::TRANSPARENT,
                        }),
                        ..button::Style::default()
                    }
                })
        });
        let mut between: Row<'_, Message> = Row::new().align_y(iced::Center);
        for (number, name) in names.enumerate() {
            if number > 0 {
                between = between.push(space().width(Fill));
            }
            between = between.push(name);
        }
        container(between)
            .padding(Padding::from([0, 14]))
            .center_y(TABS)
            .into()
    }

    fn lines_of<'a>(&'a self, icon: &'a Icon) -> Column<'a, Message> {
        let title =
            (!icon.title.is_empty()).then(|| text(&icon.title).size(12).color(look::faint()));
        let title = title.map(|title| container(title).padding(Padding::from([4, 10])));
        let mut lines = Column::new().push(title).spacing(2);
        for (number, setting) in icon.rows.iter().enumerate() {
            let at = match self.at {
                At::Down(row, choice) if row == number => Some(choice),
                _ => None,
            };
            let one = self.setting(setting, Slid::Volume, at);
            lines = lines.push(match setting.kind {
                Kind::Deed => one,
                _ => container(one).padding(Padding::from([2, 10])).into(),
            });
        }
        let says = self.says.as_deref().map(|says| {
            container(text(says).size(12).color(look::ink())).padding(Padding::from([6, 10]))
        });
        lines.push(says)
    }

    fn what_drops_down<'a>(&'a self, icon: &'a Icon) -> Element<'a, Message> {
        let card = container(self.lines_of(icon))
            .width(self.narrow())
            .padding(6)
            .style(|_| raised(12));
        // Beside it is nothing to press, only the way to put it back up.
        let away = mouse_area(container(space()).width(Fill).height(Fill)).on_press(Message::Up);
        let placed = container(iced::widget::opaque(card))
            .align_right(Fill)
            .height(Shrink)
            .padding(Padding::from([4, 14]));
        container(stack![away, placed])
            .padding(Padding::ZERO.top(HEAD))
            .into()
    }

    fn setting<'a>(
        &'a self,
        setting: &'a Setting,
        slid: Slid,
        at: Option<usize>,
    ) -> Element<'a, Message> {
        let control: Element<'a, Message> = match setting.kind {
            Kind::Switch => switch(setting, at.is_some()),
            Kind::Pick => pick(setting, at),
            Kind::Slide => self.slide(setting, slid, at),
            Kind::Link => link(setting, at.is_some()),
            Kind::Opens => opens(setting, at.is_some()),
            Kind::Shows | Kind::Acts => shows(setting, at),
            Kind::Deed => return deed(setting, at.is_some()),
            Kind::Try => return to_try(setting, at.is_some()),
            Kind::Fact => return fact(setting, at.is_some()),
            Kind::Deeds | Kind::More => return deeds(setting, at),
            Kind::Tick => return self.box_to_tick(setting, slid, at.is_some()),
            Kind::DoTicked => return self.button_under_them(setting, at.is_some()),
            Kind::Chat => return chat(setting, at),
        };
        let beside = setting.beside.as_ref().map(|choice| {
            // The name of a page opens that page, and anything else is said.
            let is_a_page = self.menu.tabs.iter().any(|tab| tab.name == choice.say);
            let say = choice.say.clone();
            button(text(&choice.label).size(12))
                .named(named(setting, &choice.label))
                .padding(Padding::from([4, 9]))
                .on_press(match is_a_page {
                    true => Message::Page(say),
                    false => Message::Pick(say),
                })
                .style(|_, status| super::choice_style(false, status))
        });
        let label = (!setting.label.is_empty()).then(|| text(look::word(&setting.label)).size(14));
        let more = match (slid, &setting.more) {
            (Slid::Row(row), Some(says)) => {
                let open = (self.explains == Some(row)).then_some(says.as_str());
                Some(more(&setting.label, row, self.at == At::More(row), open))
            }
            _ => None,
        };
        let label = (label.is_some() || more.is_some()).then(|| {
            let aside = setting.aside.as_deref();
            let aside = aside.map(|aside| text(aside).size(12).color(look::faint()));
            Row::new()
                .push(label)
                .push(aside)
                .push(more)
                .spacing(8)
                .align_y(iced::Center)
        });
        let label = label.map(|label| container(label).width(Fill));
        let line = Row::new()
            .push(label)
            .push(beside)
            .push(control)
            .spacing(16)
            .height(ROW)
            .align_y(iced::Center);
        let about = setting.about.as_deref();
        let about = about.map(|about| text(look::word(about)).size(12).color(look::faint()));
        Column::new().push(line).push(about).into()
    }

    /// The box and its name are one button. What is in it stands at the end.
    fn box_to_tick<'a>(
        &'a self,
        setting: &'a Setting,
        slid: Slid,
        here: bool,
    ) -> Element<'a, Message> {
        let Some(choice) = setting.choices.first() else {
            return space().into();
        };
        let ticked = self.is_ticked(&choice.say);
        let mark = container(text(if ticked { "✓" } else { "" }).size(13))
            .width(18)
            .height(18)
            .center_x(18)
            .center_y(18)
            .style(move |_| container::Style {
                text_color: Some(look::paper()),
                background: ticked.then(|| Background::Color(look::accent())),
                border: border::rounded(5).width(1).color(match ticked {
                    true => look::accent(),
                    false => look::faint(),
                }),
                ..container::Style::default()
            });
        let name = text(look::word(&setting.label)).size(14);
        let press = button(row![mark, name].spacing(12).align_y(iced::Center))
            .named(named(setting, &choice.label))
            .on(ticked)
            .here(here)
            .padding(Padding::from([4, 8]))
            .on_press(Message::TickBox(choice.say.clone()))
            .style(move |_, status| lit_line(here, status));
        let more = match (slid, &setting.more) {
            (Slid::Row(row), Some(says)) => {
                let open = (self.explains == Some(row)).then_some(says.as_str());
                Some(more(&setting.label, row, self.at == At::More(row), open))
            }
            _ => None,
        };
        let inside = text(look::word(&choice.label))
            .size(12)
            .color(look::faint());
        let line = Row::new()
            .push(press)
            .push(more)
            .push(space().width(Fill))
            .push(inside)
            .spacing(8)
            .align_y(iced::Center);
        let about = setting.about.as_deref();
        let about = about.map(|about| {
            let about = text(look::word(about)).size(12).color(look::faint());
            container(about).padding(Padding::ZERO.left(38))
        });
        Column::new().push(line).push(about).into()
    }

    fn button_under_them<'a>(&'a self, setting: &'a Setting, here: bool) -> Element<'a, Message> {
        let (label, line) = self.do_ticked(setting);
        button(text(label).size(14))
            .here(here)
            .padding(Padding::from([8, 18]))
            .on_press_maybe(line.map(Message::FromMenu))
            .style(move |_, status| ringed(super::choice_style(false, status), here))
            .into()
    }

    fn slide<'a>(
        &self,
        setting: &'a Setting,
        slid: Slid,
        at: Option<usize>,
    ) -> Element<'a, Message> {
        let last = u32::try_from(setting.choices.len() - 1).unwrap_or(0);
        let held = self.held.filter(|(which, _)| *which == slid);
        let shown = held.map(|(_, to)| to).or(at).or(setting.now).unwrap_or(0);
        let value = u32::try_from(shown).unwrap_or(0);
        let label = setting.choices.get(shown).map_or("", |c| &c.label);
        let lit = at.is_some();
        let held_here = slider(0..=last, value, move |to| Message::Slide(slid, to as usize))
            .on_release(Message::SlideDone)
            .width(150)
            .style(|_, _| slider::Style {
                rail: slider::Rail {
                    backgrounds: (
                        Background::Color(look::accent()),
                        Background::Color(look::edge()),
                    ),
                    width: 4.0,
                    border: border::rounded(2),
                },
                handle: slider::Handle {
                    shape: slider::HandleShape::Circle { radius: 7.0 },
                    background: Background::Color(look::ink()),
                    border_width: 0.0,
                    border_color: look::line(),
                },
            });
        let name = look::word(&setting.label);
        row![
            aloud::slider(name, label.to_string(), lit, held_here),
            container(text(label).size(13))
                .width(72)
                .padding(Padding::from([4, 0]))
                .center_x(72)
                .style(move |_| container::Style {
                    background: Some(Background::Color(look::paper())),
                    border: border::rounded(8).width(1).color(if lit {
                        look::accent()
                    } else {
                        look::line()
                    }),
                    ..container::Style::default()
                }),
        ]
        .spacing(14)
        .align_y(iced::Center)
        .into()
    }
}

/// Something that lies on top of the rest.
pub fn raised(round: u32) -> container::Style {
    container::Style {
        background: Some(Background::Color(look::paper())),
        border: border::rounded(round).width(1).color(look::line()),
        ..container::Style::default()
    }
}

/// The "i" beside a name, which stays in the background until it is wanted.
pub fn small_round(lit: bool, status: button::Status) -> button::Style {
    let lit = lit || matches!(status, button::Status::Hovered | button::Status::Pressed);
    let ink = if lit { look::ink() } else { look::faint() };
    button::Style {
        text_color: ink,
        border: border::rounded(9)
            .width(1)
            .color(if lit { look::accent() } else { look::edge() }),
        ..button::Style::default()
    }
}

/// A line that is lit under the mouse, or where the keys are.
fn lit_line(here: bool, status: button::Status) -> button::Style {
    let lit = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: lit.then_some(Background::Color(look::line())),
        text_color: look::ink(),
        border: border::rounded(8).width(1).color(match here {
            true => look::accent(),
            false => Color::TRANSPARENT,
        }),
        ..button::Style::default()
    }
}

/// What it is about comes first: "Yes" alone says nothing to someone who hears
/// it.
fn named(setting: &Setting, label: &str) -> String {
    let [about, label] = [&setting.label, label].map(look::word);
    match about.is_empty() || about == label {
        true => label,
        false => format!("{about}, {label}"),
    }
}

/// One thing to do, as wide as what it stands in.
fn deed(setting: &Setting, here: bool) -> Element<'_, Message> {
    let say = setting.choices.first().map(|choice| choice.say.clone());
    button(text(&setting.label).size(14))
        .here(here)
        .width(Fill)
        .padding(Padding::from([6, 10]))
        .on_press_maybe(say.map(Message::Pick))
        .style(move |_, status| lit_line(here, status))
        .into()
}

/// What to say, and under it what that does.
fn to_try(setting: &Setting, here: bool) -> Element<'_, Message> {
    let say = setting.choices.first().map_or("", |choice| &choice.say);
    let words = column![
        text(say).size(14),
        text(look::word(&setting.label))
            .size(12)
            .color(look::faint()),
    ];
    button(words.spacing(2))
        .named(format!("{say}. {}", setting.label))
        .here(here)
        .width(Fill)
        .padding(Padding::from([6, 10]))
        .on_press(Message::Write(say.to_string()))
        .style(move |_, status| lit_line(here, status))
        .into()
}

/// There is nothing to press, and the keys go over it all the same: that is
/// how someone who hears the window reads it.
fn fact(setting: &Setting, here: bool) -> Element<'_, Message> {
    let is = setting.choices.first().map_or("", |choice| &choice.label);
    let line = row![
        container(text(is).size(13).color(look::accent())).width(170),
        text(look::word(&setting.label)).size(13),
    ];
    let line = container(line.spacing(16))
        .width(Fill)
        .padding(Padding::from([6, 10]));
    line.style(move |_| container::Style {
        border: border::rounded(8).width(1).color(match here {
            true => look::accent(),
            false => Color::TRANSPARENT,
        }),
        ..container::Style::default()
    })
    .into()
}

fn deeds(setting: &Setting, at: Option<usize>) -> Element<'_, Message> {
    let choices = setting.choices.iter().enumerate().map(|(i, choice)| {
        let here = at == Some(i);
        button(text(look::word(&choice.label)).size(13))
            .named(named(setting, &choice.label))
            .here(here)
            .padding(Padding::from([5, 12]))
            .on_press(match setting.kind {
                Kind::More => Message::OlderChats,
                _ => Message::FromMenu(choice.say.clone()),
            })
            .style(move |_, status| ringed(super::choice_style(false, status), here))
            .into()
    });
    Row::with_children(choices).spacing(8).into()
}

/// How many of its choices are beside each other.
fn buttons_of(setting: &Setting) -> usize {
    match setting.kind {
        // One button, with other words for one, more and none.
        Kind::DoTicked => 1,
        _ => setting.choices.len(),
    }
}

/// The keys are on it.
fn ringed(usual: button::Style, here: bool) -> button::Style {
    match here {
        true => button::Style {
            border: usual.border.color(look::accent()),
            ..usual
        },
        false => usual,
    }
}

/// Buttons whose answers are read in the menu.
fn shows(setting: &Setting, at: Option<usize>) -> Element<'_, Message> {
    let press = match setting.kind {
        Kind::Acts => Message::Pick,
        _ => Message::Show,
    };
    let choices = setting.choices.iter().enumerate().map(|(i, choice)| {
        let here = at == Some(i);
        button(text(look::word(&choice.label)).size(12))
            .named(named(setting, &choice.label))
            .here(here)
            .padding(Padding::from([4, 10]))
            .on_press(press(choice.say.clone()))
            .style(move |_, status| ringed(super::choice_style(false, status), here))
            .into()
    });
    Row::with_children(choices).spacing(8).into()
}

/// Goes to a page of its own, with how things are there.
fn opens(setting: &Setting, here: bool) -> Element<'_, Message> {
    let Some(choice) = setting.choices.first() else {
        return space().into();
    };
    button(text(format!("{}  ›", choice.label)).size(13))
        .named(named(setting, &choice.label))
        .here(here)
        .padding(Padding::from([4, 10]))
        .on_press(Message::Page(choice.say.clone()))
        .style(move |_, status| lit_line(here, status))
        .into()
}

/// A chat from before: what it is about, when that was, and a way to delete it.
fn chat(setting: &Setting, at: Option<usize>) -> Element<'_, Message> {
    // Opening one is for the chat behind the menu. Deleting asks here.
    let say = |choice: usize| {
        let say = setting.choices.get(choice)?.say.clone();
        Some(match choice {
            0 => Message::FromMenu(say),
            _ => Message::Show(say),
        })
    };
    let label = |choice: usize| setting.choices.get(choice).map_or("", |c| c.label.as_str());
    let title = row![
        container(
            text(&setting.label)
                .size(14)
                .wrapping(iced::widget::text::Wrapping::None)
        )
        .width(Fill)
        .clip(true),
        text(label(0)).size(12).color(look::faint()),
    ]
    .spacing(12)
    .align_y(iced::Center);
    row![
        button(title)
            .here(at == Some(0))
            .width(Fill)
            .padding(Padding::from([4, 10]))
            .on_press_maybe(say(0))
            .style(move |_, status| lit_line(at == Some(0), status)),
        button(text(label(1)).size(12))
            .named(named(setting, label(1)))
            .here(at == Some(1))
            .padding(Padding::from([5, 10]))
            .on_press_maybe(say(1))
            .style(move |_, status| button::Style {
                text_color: match status {
                    button::Status::Hovered | button::Status::Pressed => look::cloud(),
                    _ => look::faint(),
                },
                ..lit_line(at == Some(1), status)
            }),
    ]
    .height(ROW)
    .align_y(iced::Center)
    .into()
}

fn line() -> Element<'static, Message> {
    container(space())
        .width(Fill)
        .height(1)
        .style(|_| container::Style {
            background: Some(Background::Color(look::line())),
            ..container::Style::default()
        })
        .into()
}

/// A round knob that is left when off and right when on.
fn switch(setting: &Setting, lit: bool) -> Element<'_, Message> {
    let on = setting.now == Some(1);
    let knob = container(space())
        .width(14)
        .height(14)
        .style(move |_| container::Style {
            background: Some(Background::Color(if on {
                look::inset()
            } else {
                look::ink()
            })),
            border: border::rounded(7),
            ..container::Style::default()
        });
    let knob = match on {
        true => container(knob).align_right(Fill),
        false => container(knob).align_left(Fill),
    };
    button(knob.center_y(Fill))
        .is(Is::Switch)
        .named(look::word(&setting.label))
        .on(on)
        .here(lit)
        .width(34)
        .height(18)
        .padding(Padding::from([0, 2]))
        .on_press(Message::Pick(setting.choices[usize::from(!on)].say.clone()))
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if on {
                    look::accent()
                } else {
                    look::edge()
                })),
                border: border::rounded(9)
                    .width(if lit || hovered { 1 } else { 0 })
                    .color(if on { look::ink() } else { look::accent() }),
                ..button::Style::default()
            }
        })
        .into()
}

fn pick(setting: &Setting, at: Option<usize>) -> Element<'_, Message> {
    let choices = setting.choices.iter().enumerate().map(|(i, choice)| {
        let now = setting.now == Some(i);
        let here = at == Some(i);
        button(text(&choice.label).size(12))
            .is(Is::Choice)
            .named(named(setting, &choice.label))
            .on(now)
            .here(here)
            .padding(Padding::from([4, 9]))
            .on_press(Message::Pick(choice.say.clone()))
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: now.then_some(Background::Color(look::line())),
                    text_color: if now || hovered || here {
                        look::ink()
                    } else {
                        look::faint()
                    },
                    border: border::rounded(7).width(1).color(if here {
                        look::accent()
                    } else {
                        Color::TRANSPARENT
                    }),
                    ..button::Style::default()
                }
            })
            .into()
    });
    container(Row::with_children(choices))
        .style(|_| container::Style {
            background: Some(Background::Color(look::paper())),
            border: border::rounded(8).width(1).color(look::edge()),
            ..container::Style::default()
        })
        .into()
}

fn link(setting: &Setting, lit: bool) -> Element<'_, Message> {
    let Some(choice) = setting.choices.first() else {
        return space().into();
    };
    button(text(&choice.label).size(13))
        .named(named(setting, &choice.label))
        .here(lit)
        .padding(0)
        .on_press(Message::Show(choice.say.clone()))
        .style(move |_, status| button::Style {
            background: None,
            text_color: match status {
                button::Status::Hovered | button::Status::Pressed => look::ink(),
                _ if lit => look::ink(),
                _ => look::accent(),
            },
            ..button::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use talkos_core::core::assistant::menu::{Choice, Section};

    fn setting(kind: Kind, count: usize, now: Option<usize>) -> Setting {
        Setting {
            label: "One".into(),
            kind,
            choices: (0..count)
                .map(|i| Choice {
                    label: format!("{}%", i * 5),
                    say: format!("say {i}"),
                })
                .collect(),
            now,
            beside: None,
            about: None,
            more: None,
            aside: None,
        }
    }

    fn icon(picture: Picture, press: Option<&str>, rows: Vec<Setting>) -> Icon {
        Icon {
            picture,
            about: "About".into(),
            press: press.map(str::to_string),
            title: String::new(),
            rows,
            places: vec![Setting {
                label: "Left end of the bar".into(),
                kind: Kind::Deed,
                choices: Vec::new(),
                now: None,
                beside: None,
                about: None,
                more: None,
                aside: None,
            }],
        }
    }

    fn open() -> Open {
        let tab = |name: &str, rows: Vec<Setting>| Tab {
            name: name.into(),
            title: name.into(),
            sections: vec![Section {
                title: String::new(),
                rows,
            }],
            leads: None,
            inside: None,
            note: None,
            example: None,
        };
        let menu = Menu {
            icons: vec![
                icon(Picture::Bell, Some("hush"), Vec::new()),
                icon(
                    Picture::Sound(50),
                    None,
                    vec![setting(Kind::Slide, 21, Some(10))],
                ),
                icon(
                    Picture::Power,
                    None,
                    vec![setting(Kind::Deed, 1, None), setting(Kind::Deed, 1, None)],
                ),
            ],
            tabs: vec![
                tab("chats", vec![setting(Kind::Chat, 2, None)]),
                tab(
                    "look",
                    vec![
                        setting(Kind::Pick, 3, Some(1)),
                        setting(Kind::Switch, 2, Some(1)),
                    ],
                ),
                Tab {
                    leads: Some("open settings".into()),
                    ..tab("os", Vec::new())
                },
            ],
            ..Menu::default()
        };
        Open::new(menu, "look")
    }

    fn pick(say: &str) -> Does {
        Does::Pick(say.into())
    }

    /// A press in the bar opens this, and none of the settings.
    #[test]
    fn a_picture_in_the_bar_has_a_menu_of_its_own() {
        let power = open().menu.icons[2].clone();
        let mut small = Open::alone(power.clone(), false);
        assert_eq!(small.enter(), pick("say 0"));
        small.step(false);
        small.step(true);
        assert_eq!((small.at, small.enter()), (At::Down(1, 0), pick("say 0")));
        assert!(small.size().width < 300.0 && small.size().height < 120.0);
        // A question fits in it, and a step back leads to the list again.
        small.read(Reply::ask("Want me to log you out?", "yes"));
        assert!(small.size().height >= 150.0);
        assert_eq!(small.up(), Some(Does::Back(true)));
        assert_eq!(small.down, Some(0));
        assert_eq!(small.up(), None);
        // It stays the same picture, wherever that is now.
        small.take(Menu {
            in_the_bar: vec![power],
            ..open().menu
        });
        assert_eq!(small.menu.icons.len(), 1);
        assert_eq!(small.menu.icons[0].picture, Picture::Power);
        assert!(!small.goes_on());
    }

    #[test]
    fn works_with_the_keys_alone() {
        let mut open = open();
        // The part from last time, and the keys on its name.
        assert_eq!((open.name(), open.at), ("look", At::Tabs));
        assert_eq!(open.enter(), Does::Nothing);
        open.step(true);
        // Starts at how it is, and stops at the ends.
        assert_eq!(open.enter(), pick("say 1"));
        open.along(true);
        open.along(true);
        assert_eq!(open.enter(), pick("say 2"));
        open.step(true);
        open.step(true);
        // On, so Enter switches it off.
        assert_eq!(open.enter(), pick("say 0"));
        open.step(false);
        assert_eq!(open.at, At::Row(0, 1));
        open.step(false);
        open.along(false);
        assert_eq!(open.name(), "chats");
        open.along(false);
        open.step(true);
        assert_eq!(open.enter(), Does::Say("say 0".into()));
        // Deleting asks right here.
        open.along(true);
        assert_eq!(open.enter(), Does::Show("say 1".into()));
        open.step(false);
        open.along(true);
        open.along(true);
        assert_eq!(open.enter(), Does::Leave("open settings".into()));
    }

    #[test]
    fn the_pictures_work_with_the_keys_too() {
        let mut open = open();
        open.step(false);
        assert_eq!(open.enter(), pick("hush"));
        open.along(true);
        open.along(true);
        assert_eq!(open.enter(), Does::Nothing);
        assert_eq!((open.down, open.at), (Some(2), At::Down(0, 0)));
        open.step(true);
        open.step(true);
        assert_eq!(open.enter(), pick("say 0"));
        // Esc puts it up again, and only then closes the menu.
        assert_eq!(open.up(), Some(Does::Nothing));
        assert_eq!((open.down, open.at), (None, At::Icon(2)));
        assert_eq!(open.up(), None);
        open.step(true);
        assert_eq!(open.at, At::Tabs);
    }

    /// Nothing that is asked or answered here needs the menu to go away.
    #[test]
    fn a_question_is_answered_right_there() {
        let mut open = open();
        open.read(Reply::ask("Really?", "Yes"));
        assert!(open.asks());
        // Enter in passing is the way back, and no yes.
        assert_eq!(open.enter(), Does::Back(true));
        assert!(open.page.is_none());
        open.read(Reply::ask("Really?", "yes"));
        open.step(true);
        assert_eq!(open.enter(), Does::Show("yes".into()));
        assert_eq!(open.up(), Some(Does::Back(true)));
        assert_eq!((open.up(), open.name()), (None, "look"));
    }

    /// A page behind a tab leads back to it.
    #[test]
    fn a_page_belongs_to_its_tab() {
        let mut open = open();
        open.menu.tabs[1].sections[0].rows[0] = Setting {
            choices: vec![Choice {
                label: "2 folders".into(),
                say: "folders".into(),
            }],
            ..setting(Kind::Opens, 1, None)
        };
        open.menu.tabs.push(Tab {
            name: "folders".into(),
            inside: Some("look".into()),
            example: None,
            ..open.menu.tabs[0].clone()
        });
        open.step(true);
        assert_eq!(open.enter(), Does::Nothing);
        assert_eq!((open.tab, open.name()), (3, "look"));
        // Along the names there is no such page.
        open.along(true);
        assert_eq!(open.name(), "os");
        open.along(true);
        assert_eq!(open.name(), "os");
        open.to("folders");
        assert_eq!(open.up(), Some(Does::Nothing));
        assert_eq!((open.tab, open.up()), (1, None));
    }

    /// All, some and none, with the pointer and with the keys.
    #[test]
    fn boxes_are_ticked_here_and_run_there() {
        let tick = |word: &str, now: usize| Setting {
            choices: vec![Choice {
                label: String::new(),
                say: word.to_string(),
            }],
            ..setting(Kind::Tick, 1, Some(now))
        };
        let words = ["Delete this one", "Delete these {many}", "Tick something"];
        let run = |label: &str| Choice {
            label: label.to_string(),
            say: "$ talkos delete {ticked}".to_string(),
        };
        let button = Setting {
            choices: words.map(run).to_vec(),
            ..setting(Kind::DoTicked, 3, None)
        };
        let mut open = open();
        open.menu.tabs[0].sections[0].rows = vec![
            tick(EVERYTHING, 0),
            tick("chats", 0),
            tick("lists", 0),
            tick(LOCKED, 0),
            button.clone(),
        ];
        open.show(0);
        let says = |open: &Open| open.do_ticked(&button);
        assert_eq!(says(&open), ("Tick something".to_string(), None));
        open.at = At::Row(4, 0);
        assert_eq!(open.enter(), Does::Nothing);
        open.at = At::Row(2, 0);
        assert_eq!(open.enter(), Does::Nothing);
        open.at = At::Row(4, 0);
        let line = "$ talkos delete lists".to_string();
        assert_eq!(open.enter(), Does::Leave(line));
        assert_eq!(says(&open).0, "Delete this one");
        // The one above takes the rest along, and a second time all of it off.
        open.tick(EVERYTHING);
        open.tick(LOCKED);
        let all = Some("$ talkos delete everything --locked".to_string());
        assert_eq!(says(&open), ("Delete these 2".to_string(), all));
        open.tick("chats");
        assert!(!open.is_ticked(EVERYTHING) && open.is_ticked("lists"));
        open.tick(EVERYTHING);
        open.tick(EVERYTHING);
        assert_eq!(says(&open).1, None);
        // Coming back starts over.
        open.tick("chats");
        open.show(0);
        assert!(!open.is_ticked("chats"));
    }

    #[test]
    fn a_picture_closes_what_it_opened() {
        let mut open = open();
        open.press(2);
        open.press(1);
        assert_eq!(open.down, Some(1));
        open.press(1);
        assert_eq!(open.down, None);
    }

    #[test]
    fn the_wheel_moves_the_volume_in_whole_steps() {
        let mut open = open();
        assert!(!open.scroll_the_volume(0.4));
        assert_eq!(open.slid(), None);
        assert!(open.scroll_the_volume(0.7));
        assert!(open.scroll_the_volume(1.0));
        assert_eq!(open.slid().as_deref(), Some("say 12"));
        assert!(open.scroll_the_volume(-50.0));
        assert_eq!(open.slid().as_deref(), Some("say 0"));
    }

    #[test]
    fn a_name_that_leads_elsewhere_is_no_part_to_open_at() {
        let mut open = open();
        open.to("os");
        assert_eq!(open.name(), "look");
        open.to("nothing like it");
        assert_eq!(open.name(), "look");
    }

    /// By mouse and by keys: it comes, it goes, and one more press on the same
    /// "i" doesn't bring it back.
    #[test]
    fn what_a_setting_does_comes_and_goes() {
        let mut open = open();
        let mut rows: Vec<&mut Setting> = open.menu.tabs[0]
            .sections
            .iter_mut()
            .flat_map(|section| &mut section.rows)
            .collect();
        rows[0].more = Some("Words".into());
        open.show(0);
        assert_eq!(open.explain(0).as_deref(), Some("Words"));
        assert_eq!(open.explain(0), None);
        assert_eq!(open.explain(0).as_deref(), Some("Words"));
        // Pressed somewhere else: only that one goes.
        open.no_more(1);
        assert_eq!(open.explains, Some(0));
        open.no_more(0);
        assert_eq!(open.explains, None);
        assert_eq!(open.explain(0).as_deref(), Some("Words"));
        assert_eq!(open.up(), Some(Does::Nothing));
        assert!(open.explains.is_none());

        open.step(true);
        while open.at != At::Row(0, 0) {
            open.along(false);
        }
        open.along(false);
        assert_eq!(open.at, At::More(0));
        assert_eq!(open.enter(), Does::Tell("Words".into()));
        open.along(true);
        assert_eq!((open.at, open.explains), (At::Row(0, 0), None));
    }

    #[test]
    fn the_right_button_asks_where_a_picture_goes() {
        let mut open = open();
        let bell = open.number_of(Corner::Notifications).unwrap();
        // The left one does what it always did.
        assert_eq!(open.press(bell), Does::Pick("hush".into()));
        open.ask_where(bell);
        assert_eq!((open.down, open.below().len()), (Some(bell), 1));
        open.it_went();
        assert_eq!(open.down, None);
        // And the next press is about the picture itself again.
        let power = open.number_of(Corner::Power).unwrap();
        open.ask_where(power);
        open.down = None;
        open.press(power);
        assert!(open.places.is_none());
        assert_eq!(open.number_of(Corner::Network), None);
    }

    /// Twelve chats at first, twelve more with each press, and the button goes
    /// with the last of them.
    #[test]
    fn older_chats_make_the_list_longer() {
        let mut open = open();
        open.show(0);
        let chats = (0..30).map(|_| setting(Kind::Chat, 2, None));
        let more = setting(Kind::More, 1, None);
        open.menu.tabs[0].sections[0].rows = chats.chain([more]).collect();
        assert_eq!(open.rows().count(), 13);
        open.at = At::Row(12, 0);
        assert_eq!(open.enter(), Does::Nothing);
        assert_eq!(open.rows().count(), 25);
        assert_eq!(open.rows().nth(12).unwrap().kind, Kind::Chat);
        open.shows_older();
        assert_eq!(open.rows().count(), 30);
        assert!(open.rows().all(|row| row.kind == Kind::Chat));
        // Coming back starts over.
        open.show(0);
        assert_eq!(open.rows().count(), 13);
    }
}
