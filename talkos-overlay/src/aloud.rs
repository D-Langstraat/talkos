// ============================================================================
// File: talkos-overlay/src/aloud.rs
// Module: Aloud (for screen readers)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What the window says to someone who hears it.
//
// A screen reader asks the desktop what is in a window. The toolkit (iced)
// has no answer to that, so it is given here, beside it: after each change
// the window that was really drawn is gone through, piece by piece, and that
// becomes a tree of names, roles and places.
//
//   - Nothing of the tree is written by hand, so a button that is added later
//     is in it by itself. For that, every button of the window has to be the
//     one from this file. A test looks for others.
//   - The tree goes to the desktop through AccessKit.
//   - While nobody listens, none of this runs.
//   - by_tab.rs uses the same pieces to reach every button with Tab.
// ============================================================================

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use accesskit::{
    Action, ActionData, ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, Live,
    Node, NodeId, Rect, Role, TextPosition, TextSelection, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use accesskit_unix::Adapter;
use iced::advanced::widget::operation::{Operation, Outcome, Scrollable};
use iced::advanced::widget::{self, tree, Id, Widget};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Shell};
use iced::futures::channel::mpsc as post;
use iced::widget::button as theirs;
use iced::{Element, Event, Length, Padding, Rectangle, Renderer, Size, Task, Theme, Vector};

use talkos_core::core::assistant::brain::Source;
use talkos_core::core::assistant::Reply;
use talkos_core::t;

use super::Message;
use crate::by_tab;

// ============================================================================
// Public API: What a Piece of the Window Is
// ============================================================================

/// What a piece of the window is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Is {
    /// Everything in the window with this name.
    Window,
    /// Text that can only be read.
    Words,
    Button,
    Switch,
    Tab,
    /// One of several that can be picked.
    Choice,
    Slider,
    /// Where something is typed.
    Field,
    /// The same, for what nobody may see or hear.
    Secret,
}

/// What is known about one piece of the window. `name` is None when the words
/// on it are its name, `does` is what a press sends, and `on` says whether it
/// is switched on, for what can be.
#[derive(Debug, Clone)]
pub struct Thing {
    is: Is,
    name: Option<String>,
    does: Option<Message>,
    on: Option<bool>,
    /// The keys are here.
    here: bool,
    /// They came here with Tab, and a line around it shows that.
    ring: bool,
    /// What is typed, and where in it the next letter goes: line and letter.
    typed: Option<(String, (usize, usize))>,
}

impl Thing {
    /// Returns a piece of this kind with nothing else known about it.
    fn new(is: Is) -> Self {
        Self {
            is,
            name: None,
            does: None,
            on: None,
            here: false,
            ring: false,
            typed: None,
        }
    }
}

/// Put around a thing while the window is gone through, so that what comes
/// between Begin and End is known to be inside of it.
enum Mark {
    Begin(Box<Thing>),
    End,
}

/// Tells of words in a text that can be pressed.
///
/// `operation` is what goes through the window, `bounds` is where the words
/// are, `name` is the words themselves and `does` is what a press sends.
pub(crate) fn a_button(
    operation: &mut dyn Operation,
    bounds: Rectangle,
    name: &str,
    does: Message,
) {
    let thing = Thing {
        name: Some(name.to_string()),
        does: Some(does),
        ..Thing::new(Is::Button)
    };
    operation.custom(None, bounds, &mut Mark::Begin(Box::new(thing)));
    operation.custom(None, bounds, &mut Mark::End);
}

/// A part of the window that says what it is. For the eye it changes nothing.
///
/// `inside` is drawn just the same without this.
pub struct Named<'a> {
    inside: Element<'a, Message>,
    thing: Thing,
}

/// Names a whole window. The one that is `in_front` hides what is behind it,
/// so only that one is read.
pub(crate) fn window<'a>(
    name: &str,
    in_front: bool,
    inside: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let thing = Thing {
        name: Some(name.to_string()),
        here: in_front,
        ..Thing::new(Is::Window)
    };
    around(thing, inside)
}

/// Names the line to type in. `typed` is what stands in it, `at` is the place
/// of the next letter as line and letter, and `here` says if the keys are in
/// it.
pub(crate) fn field<'a>(
    name: String,
    typed: String,
    at: (usize, usize),
    here: bool,
    inside: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let thing = Thing {
        name: Some(name),
        typed: Some((typed, at)),
        here,
        ..Thing::new(Is::Field)
    };
    around(thing, inside)
}

/// Names the line where a password goes.
///
/// Only how many letters there are gets out of here, the way every password
/// box shows it. The password itself is not even handed to this function.
pub(crate) fn secret<'a>(
    name: String,
    letters: usize,
    here: bool,
    inside: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let thing = Thing {
        name: Some(name),
        typed: Some(("\u{2022}".repeat(letters), (0, letters))),
        here,
        ..Thing::new(Is::Secret)
    };
    around(thing, inside)
}

/// Names a slider. `now` is its value in words, like "50%".
pub(crate) fn slider<'a>(
    name: String,
    now: String,
    here: bool,
    inside: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let thing = Thing {
        name: Some(name),
        typed: Some((now, (0, 0))),
        here,
        ..Thing::new(Is::Slider)
    };
    around(thing, inside)
}

/// Puts `thing` around `inside`, which every function above ends with.
fn around<'a>(thing: Thing, inside: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let inside = inside.into();
    Element::new(Named { inside, thing })
}

// ============================================================================
// Public API: The Button
// ============================================================================

/// The toolkit's button, which also says what it is. What is written on it is
/// its name, and one with only a picture gets one with [`Press::named`].
pub struct Press<'a> {
    press: theirs::Button<'a, Message>,
    thing: Thing,
}

/// Returns a button with `content` on it. It does nothing until it gets
/// something with `on_press`.
pub(crate) fn button<'a>(content: impl Into<Element<'a, Message>>) -> Press<'a> {
    Press {
        press: theirs(content),
        thing: Thing::new(Is::Button),
    }
}

impl<'a> Press<'a> {
    /// Gives it a name of its own, instead of what is written on it.
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.thing.name = Some(name.into());
        self
    }

    /// Says that it is something else than a button, like a tab or a switch.
    pub fn is(mut self, is: Is) -> Self {
        self.thing.is = is;
        self
    }

    /// Switched on, or the one that was picked.
    pub fn on(mut self, on: bool) -> Self {
        self.thing.on = Some(on);
        self
    }

    /// Says whether the keys are on it.
    pub fn here(mut self, here: bool) -> Self {
        self.thing.here = here;
        self
    }

    /// Sets what a press sends.
    pub(crate) fn on_press(self, does: Message) -> Self {
        self.on_press_maybe(Some(does))
    }

    /// The same, and None makes a button that can not be pressed. Both the
    /// toolkit and the screen reader get to know.
    pub(crate) fn on_press_maybe(mut self, does: Option<Message>) -> Self {
        self.press = self.press.on_press_maybe(does.clone());
        self.thing.does = does;
        self
    }

    /// Room between the edge and the content. This one and the next three are
    /// handed on to the toolkit's button.
    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.press = self.press.padding(padding);
        self
    }

    /// How wide it is.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.press = self.press.width(width);
        self
    }

    /// How high it is.
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.press = self.press.height(height);
        self
    }

    /// How it looks. `style` gets the theme, and whether the mouse is over it.
    pub fn style(mut self, style: impl Fn(&Theme, theirs::Status) -> theirs::Style + 'a) -> Self {
        self.press = self.press.style(style);
        self
    }
}

impl<'a> From<Press<'a>> for Element<'a, Message> {
    /// Turns it into something that can be shown. Only here it is known what
    /// it does, so here it is looked up whether Tab has led to it.
    fn from(mut press: Press<'a>) -> Self {
        let does = press.thing.does.as_ref();
        press.thing.ring = does.is_some_and(by_tab::is_here);
        press.thing.here |= press.thing.ring;
        around(press.thing, press.press)
    }
}

// ============================================================================
// Integration Points: The Toolkit
// ============================================================================

impl Widget<Message, Theme, Renderer> for Named<'_> {
    /// Called when something goes through the window. It puts its two marks
    /// around whatever the content tells.
    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let (id, bounds) = (None, layout.bounds());
        operation.custom(id, bounds, &mut Mark::Begin(Box::new(self.thing.clone())));
        let inside = self.inside.as_widget_mut();
        inside.operate(tree, layout, renderer, operation);
        operation.custom(id, bounds, &mut Mark::End);
    }

    // The rest is what is inside.

    /// Which kind of memory the toolkit keeps for it.
    fn tag(&self) -> tree::Tag {
        self.inside.as_widget().tag()
    }

    /// That memory as it is in the beginning.
    fn state(&self) -> tree::State {
        self.inside.as_widget().state()
    }

    /// The memory of the parts inside.
    fn children(&self) -> Vec<widget::Tree> {
        self.inside.as_widget().children()
    }

    /// Brings that memory up to date after a change.
    fn diff(&self, tree: &mut widget::Tree) {
        self.inside.as_widget().diff(tree);
    }

    /// How much room it wants.
    fn size(&self) -> Size<Length> {
        self.inside.as_widget().size()
    }

    /// What it says about its size before everything is laid out.
    fn size_hint(&self) -> Size<Length> {
        self.inside.as_widget().size_hint()
    }

    /// Finds out where everything goes.
    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.inside.as_widget_mut().layout(tree, renderer, limits)
    }

    /// Draws the content, and the line around it if Tab has led here.
    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let inside = self.inside.as_widget();
        inside.draw(tree, renderer, theme, style, layout, cursor, viewport);
        if self.thing.ring {
            by_tab::draw_the_line(renderer, layout.bounds());
        }
    }

    /// Hands on what the mouse and the keys do.
    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let inside = self.inside.as_widget_mut();
        inside.update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    /// Which shape the mouse pointer has over it.
    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let inside = self.inside.as_widget();
        inside.mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    /// What lies over the rest of the window, if the content has something
    /// like that.
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let inside = self.inside.as_widget_mut();
        inside.overlay(tree, layout, renderer, viewport, translation)
    }
}

// ============================================================================
// Public API: What Was Found
// ============================================================================

/// One thing that was found, in the order in which it is read.
#[derive(Debug, Clone)]
pub struct Piece {
    thing: Thing,
    /// The window it is in.
    window: usize,
    bounds: Rectangle,
    /// What is written on it.
    words: Vec<String>,
    /// The part of the window that it moves in, when that is the talk.
    moves_in: Option<Rectangle>,
}

impl Piece {
    /// Something to press, for whoever goes there with Tab.
    ///
    /// Returns what it does and where it is, or None for something that can
    /// not be pressed or has no size.
    pub(crate) fn stop(&self) -> Option<(&Message, Rectangle)> {
        let there = self.bounds.width > 0.0 && self.bounds.height > 0.0;
        let does = self.thing.does.as_ref().filter(|_| there)?;
        Some((does, self.bounds))
    }

    /// Whether something is typed into it.
    pub(crate) fn is_typed_in(&self) -> bool {
        matches!(self.thing.is, Is::Field | Is::Secret)
    }

    /// The number of the window it is in, counted from 1. Zero stands for no
    /// window.
    pub(crate) fn window(&self) -> usize {
        self.window
    }

    /// The part of the window that it moves in, when it is in the talk.
    pub(crate) fn moves_in(&self) -> Option<Rectangle> {
        self.moves_in
    }

    /// Its name: the one it was given, or else the words that are written on
    /// it.
    fn name(&self) -> String {
        match &self.thing.name {
            Some(name) => name.clone(),
            None => self.words.join(", "),
        }
    }
}

// ============================================================================
// Internal Helpers: Going Through the Window
// ============================================================================

/// Signs that stand in the window for the eye alone.
///
/// A text of nothing else is not read.
const SIGNS: &str = "\u{203a}\u{2039}\u{d7}\u{2026} ";

/// Goes through the window.
#[derive(Default)]
struct Look {
    pieces: Vec<Piece>,
    /// What we are in, the innermost last.
    open: Vec<usize>,
    window: usize,
    /// How far everything here is scrolled away, and what is about to be.
    away: Vector,
    next: Vector,
    /// Where the talk is seen, while we are in it, and what is about to be.
    talk: Option<Rectangle>,
    next_talk: Option<Rectangle>,
}

impl Look {
    /// Adds a piece and returns its place in the list.
    fn found(&mut self, thing: Thing, bounds: Rectangle) -> usize {
        self.pieces.push(Piece {
            thing,
            window: self.window,
            // The toolkit gives places as if nothing were scrolled. This makes
            // them places on the screen.
            bounds: bounds - self.away,
            words: Vec::new(),
            moves_in: self.talk,
        });
        self.pieces.len() - 1
    }
}

impl Operation<Vec<Piece>> for Look {
    /// Called for everything that has parts. `go_on` goes through the parts,
    /// and afterwards all is as it was before, because what comes next is
    /// outside again.
    fn traverse(&mut self, go_on: &mut dyn FnMut(&mut dyn Operation<Vec<Piece>>)) {
        let before = self.away;
        self.away = before + std::mem::replace(&mut self.next, Vector::ZERO);
        let talk = self.talk;
        self.talk = self.next_talk.take().or(talk);
        go_on(self);
        self.talk = talk;
        self.away = before;
    }

    /// Called for a part that scrolls, right before `traverse` goes into it.
    /// So what it says is only noted here and counts from there on.
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _all: Rectangle,
        away: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.next = away;
        self.next_talk = (id == Some(&Id::new(crate::TALK))).then_some(bounds);
    }

    /// Called for each text. It becomes a piece of its own, or belongs to the
    /// button that it is written on.
    fn text(&mut self, _id: Option<&Id>, bounds: Rectangle, text: &str) {
        let text = text.trim();
        // A sign like the small angle at the end of a line is for the eye.
        if !text
            .chars()
            .any(|c| !c.is_ascii_punctuation() && !SIGNS.contains(c))
        {
            return;
        }
        let inside = self.open.last().map(|at| self.pieces[*at].thing.is);
        match inside {
            // What is typed is known from `field` and `secret` already. A
            // second way to it must not exist for a password.
            Some(Is::Field | Is::Secret) => {}
            None | Some(Is::Window | Is::Words) => {
                let at = self.found(Thing::new(Is::Words), bounds);
                self.pieces[at].words.push(text.to_string());
            }
            Some(_) => {
                let at = self.open[self.open.len() - 1];
                self.pieces[at].words.push(text.to_string());
            }
        }
    }

    /// Called for our own marks, and for those of others, which are passed
    /// over.
    fn custom(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn std::any::Any) {
        match state.downcast_mut::<Mark>() {
            Some(Mark::Begin(thing)) => {
                if thing.is == Is::Window {
                    self.window += 1;
                }
                let at = self.found((**thing).clone(), bounds);
                self.open.push(at);
            }
            Some(Mark::End) => {
                self.open.pop();
            }
            None => {}
        }
    }

    /// Hands over all that was found.
    fn finish(&self) -> Outcome<Vec<Piece>> {
        Outcome::Some(self.pieces.clone())
    }
}

// ============================================================================
// Public API: What Is Read Out
// ============================================================================

/// Everything that is in the windows right now.
///
/// It comes back as a list, in the order in which it is read.
pub fn look() -> Task<Vec<Piece>> {
    widget::operate(Look::default())
}

/// More lines than this of what a command printed are only counted. A question
/// is about all of it.
const SHORT: usize = 8;

/// Returns an answer as it is read out.
///
/// The marks around code are left out, and a long output is cut to its first
/// lines, with a word on how many more there are.
pub fn answer(reply: &Reply) -> String {
    let text = reply.text.lines();
    let text = text.filter(|line| !line.trim_start().starts_with("```"));
    let mut all: Vec<String> = text.map(str::to_string).collect();
    if let Some(details) = &reply.details {
        let lines: Vec<&str> = details.lines().collect();
        let read = match lines.len() > SHORT && !reply.asks {
            true => SHORT / 2,
            false => lines.len(),
        };
        all.extend(lines[..read].iter().map(ToString::to_string));
        let more = lines.len() - read;
        if more > 0 {
            all.push(t!("window_aloud.on_the_screen", count = more));
        }
    }
    all.extend(reply.changed.clone());
    all.extend(choices(reply.choices.iter().map(|c| c.label.as_str())));
    all.extend(reply.credit.clone());
    if matches!(reply.source, Source::Cloud(_)) {
        all.push(t!("window_aloud.in_the_cloud").to_string());
    }
    all.join("\n")
}

/// Returns what there is to pick from, with the numbers that pick it, or None
/// if there is nothing.
pub fn choices<'a>(labels: impl Iterator<Item = &'a str>) -> Option<String> {
    let all = labels.enumerate();
    let all: Vec<String> = all
        .map(|(i, label)| format!("{}, {label}", i + 1))
        .collect();
    (!all.is_empty()).then(|| t!("window_aloud.choices", all = all.join(". ")))
}

/// What the screen reader wants.
#[derive(Debug, Clone)]
pub enum Wants {
    /// Someone began to listen, or stopped.
    Hear(bool),
    /// To press or reach what has this number.
    Press(u64),
    /// To write something into the line.
    Write(String),
}

// ============================================================================
// Integration Points: The Screen Reader
// ============================================================================

/// What AccessKit calls when a screen reader wants something. It can call from
/// another thread, so all of it goes through a channel to the window.
#[derive(Clone)]
struct Ear(post::UnboundedSender<Wants>);

impl ActivationHandler for Ear {
    /// Someone began to listen.
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let _ = self.0.unbounded_send(Wants::Hear(true));
        // It comes with the next look at the window, a moment later.
        None
    }
}

impl DeactivationHandler for Ear {
    /// Nobody listens any more.
    fn deactivate_accessibility(&mut self) {
        let _ = self.0.unbounded_send(Wants::Hear(false));
    }
}

impl ActionHandler for Ear {
    /// Someone presses a thing or writes into the line. Everything else that
    /// may be asked for is passed over.
    fn do_action(&mut self, asked: ActionRequest) {
        let wants = match (asked.action, asked.data) {
            (Action::Click, _) => Wants::Press(asked.target_node.0),
            (Action::SetValue | Action::ReplaceSelectedText, Some(ActionData::Value(value))) => {
                Wants::Write(value.into())
            }
            _ => return,
        };
        let _ = self.0.unbounded_send(wants);
    }
}

/// The line to the screen reader.
#[derive(Default)]
pub struct Voice {
    line: Option<Adapter>,
    listens: bool,
    /// One of our windows has them.
    keys: bool,
    /// What each number does when it is pressed.
    does: HashMap<u64, Message>,
    /// To be said, and what is said right now, with a number that is new each
    /// time, so that the same words are said again.
    to_say: Vec<String>,
    said: Option<(u64, String)>,
    count: u64,
}

const ROOT: NodeId = NodeId(1);
/// What is said by itself has its numbers here.
const SAID: u64 = 1000;

impl Voice {
    /// Tells the desktop that there is something to hear.
    ///
    /// Returns it together with the task that brings what the screen reader
    /// wants.
    pub fn begin() -> (Self, Task<Wants>) {
        let (sender, receiver) = post::unbounded();
        let ear = Ear(sender);
        // Only a line to the desktop. It waits there until someone listens.
        let line = Adapter::new(ear.clone(), ear.clone(), ear);
        let voice = Self {
            line: Some(line),
            ..Self::default()
        };
        (voice, Task::stream(receiver))
    }

    /// Whether someone listens.
    pub fn listens(&self) -> bool {
        self.listens
    }

    /// Notes whether someone listens. What `Wants::Hear` says belongs in here.
    pub fn is_heard(&mut self, listens: bool) {
        self.listens = listens;
    }

    /// Tells the screen reader whether one of our windows has the keys.
    pub fn has_the_keys(&mut self, focused: bool) {
        self.keys = focused;
        if let Some(line) = &mut self.line {
            line.update_window_focus_state(focused);
        }
    }

    /// The same for the menu, which is one window with the other one here.
    /// False when that was known.
    pub fn is_new_there(&mut self, focused: bool) -> bool {
        let new = self.keys != focused;
        if new {
            self.has_the_keys(focused);
        }
        new
    }

    /// Said once, right after what is being said.
    ///
    /// Nothing happens when nobody listens.
    pub fn say(&mut self, words: impl Into<String>) {
        let words = words.into();
        if self.listens && !words.trim().is_empty() {
            self.to_say.push(words);
        }
    }

    /// Returns what a press on the thing with this number does, or None if it
    /// is gone.
    pub(crate) fn pressed(&self, number: u64) -> Option<Message> {
        self.does.get(&number).cloned()
    }

    /// Hands the window as it is now to the screen reader, with whatever is to
    /// be said.
    pub fn shows(&mut self, pieces: &[Piece]) {
        // All that waits is said at once. The new number is what makes the
        // screen reader notice.
        if !self.to_say.is_empty() {
            self.count += 1;
            let words = std::mem::take(&mut self.to_say).join("\n");
            self.said = Some((SAID + self.count, words));
        }
        let (update, does) = tree_of(pieces, self.said.as_ref());
        self.does = does;
        if let Some(line) = &mut self.line {
            line.update_if_active(|| update);
        }
    }
}

// ============================================================================
// Internal Helpers: The Tree
// ============================================================================

/// Returns a number that stays the same as long as the thing does.
///
/// It is made from what the thing is and its name. `seen` counts how often
/// that came already, so that two buttons with the same name get two numbers.
fn number(piece: &Piece, name: &str, seen: &mut HashMap<u64, u64>) -> NodeId {
    let mut hash = DefaultHasher::new();
    (piece.thing.is, name).hash(&mut hash);
    // Far away from the ones that are given out here.
    // The highest bit is always set, and the numbers given out here never have
    // it.
    let mut hash = hash.finish() | 1 << 63;
    let again = seen.entry(hash).or_default();
    hash = hash.wrapping_add(*again << 8) | 1 << 63;
    *again += 1;
    NodeId(hash)
}

/// The same place in the form that AccessKit wants.
fn place(bounds: Rectangle) -> Rect {
    Rect {
        x0: bounds.x.into(),
        y0: bounds.y.into(),
        x1: (bounds.x + bounds.width).into(),
        y1: (bounds.y + bounds.height).into(),
    }
}

/// Makes the tree for the screen reader, and the list of what each number
/// does.
///
/// Only the window in front is in it, because it hides the other one. `said`
/// is what is to be said by itself, with its number.
fn tree_of(pieces: &[Piece], said: Option<&(u64, String)>) -> (TreeUpdate, HashMap<u64, Message>) {
    let windows = pieces.iter().filter(|piece| piece.thing.is == Is::Window);
    let front = windows.max_by_key(|piece| piece.thing.here);
    let front = front.map_or(0, |piece| piece.window);
    let mut root = Node::new(Role::Window);
    let mut children = Vec::new();
    let mut nodes = Vec::new();
    let mut does = HashMap::new();
    let mut seen = HashMap::new();
    let mut focus = ROOT;
    for piece in pieces.iter().filter(|piece| piece.window == front) {
        let name = piece.name();
        let thing = &piece.thing;
        let role = match thing.is {
            Is::Window => {
                root.set_label(name);
                root.set_bounds(place(piece.bounds));
                continue;
            }
            Is::Words => Role::Label,
            Is::Button => Role::Button,
            Is::Switch => Role::Switch,
            Is::Tab => Role::Tab,
            Is::Choice => Role::RadioButton,
            Is::Slider => Role::Slider,
            Is::Field => Role::MultilineTextInput,
            Is::Secret => Role::PasswordInput,
        };
        let id = number(piece, &name, &mut seen);
        let mut node = Node::new(role);
        node.set_bounds(place(piece.bounds));
        match thing.is {
            Is::Words => node.set_value(name),
            _ => node.set_label(name),
        }
        if let Some(on) = thing.on {
            match thing.is {
                Is::Tab => node.set_selected(on),
                _ => node.set_toggled(Toggled::from(on)),
            }
        }
        if let Some(message) = &thing.does {
            node.add_action(Action::Click);
            does.insert(id.0, message.clone());
        }
        match (&thing.typed, thing.is) {
            (Some((now, _)), Is::Slider) => node.set_value(now.as_str()),
            (Some((typed, at)), _) => {
                if thing.is == Is::Field {
                    node.add_action(Action::SetValue);
                }
                let runs = lines_of(id, typed);
                let ids: Vec<NodeId> = runs.iter().map(|(id, _)| *id).collect();
                // A line that is not in the list would end the program, so the
                // last one counts then.
                let line = at.0.min(ids.len() - 1);
                let caret = TextPosition {
                    node: ids[line],
                    character_index: at.1,
                };
                node.set_text_selection(TextSelection {
                    anchor: caret,
                    focus: caret,
                });
                node.set_children(ids);
                nodes.extend(runs);
            }
            (None, _) => {}
        }
        if thing.is != Is::Words {
            node.add_action(Action::Focus);
        }
        if thing.here {
            focus = id;
        }
        children.push(id);
        nodes.push((id, node));
    }
    if let Some((number, words)) = said {
        let mut node = Node::new(Role::Label);
        node.set_value(words.as_str());
        // "Live" text is read out by itself as soon as it is there. "Polite"
        // waits until the current words are over.
        node.set_live(Live::Polite);
        children.push(NodeId(*number));
        nodes.push((NodeId(*number), node));
    }
    root.set_children(children);
    nodes.push((ROOT, root));
    let update = TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(ROOT)),
        tree_id: TreeId::ROOT,
        focus,
    };
    (update, does)
}

/// What is typed, line by line, so that it can be gone through letter by
/// letter.
///
/// `field` is the number of the line to type in. Its lines get the numbers
/// right after that one.
fn lines_of(field: NodeId, typed: &str) -> Vec<(NodeId, Node)> {
    let count = typed.split('\n').count();
    let lines = typed.split('\n').enumerate();
    lines
        .map(|(at, line)| {
            let whole = match at + 1 < count {
                true => format!("{line}\n"),
                false => line.to_string(),
            };
            let mut node = Node::new(Role::TextRun);
            let letters: Vec<u8> = whole.chars().map(|c| c.len_utf8() as u8).collect();
            let starts: Vec<u8> = word_starts(&whole);
            node.set_character_lengths(letters);
            node.set_word_starts(starts);
            node.set_value(whole);
            (NodeId(field.0.wrapping_add(at as u64 + 1)), node)
        })
        .collect()
}

/// Returns the places in `line` where a word begins.
///
/// A place is one byte, so words are only told apart in the first 256 letters.
fn word_starts(line: &str) -> Vec<u8> {
    let mut before = true;
    let mut starts = Vec::new();
    for (at, letter) in line.chars().enumerate().take(256) {
        let gap = letter.is_whitespace();
        if before && !gap {
            starts.push(at as u8);
        }
        before = gap;
    }
    starts
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{At, Open};
    use crate::App;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::operation::black_box;
    use iced::futures::executor::block_on;
    use iced::window;
    use iced::{Font, Pixels};
    use talkos_core::core::assistant::menu::{
        Choice as Pick, Icon, Kind, Menu, Picture, Row, Section, Tab,
    };
    use talkos_core::core::assistant::Choice;
    use talkos_core::core::exec::answers::Question;

    /// Goes through a window without a screen and returns what was found.
    fn seen(app: &App, id: window::Id) -> Vec<Piece> {
        let new = <Renderer as Headless>::new(Font::DEFAULT, Pixels(16.0), None);
        let renderer = block_on(new).unwrap();
        let mut all = app.view(id);
        let mut tree = widget::Tree::new(&all);
        let limits = layout::Limits::new(Size::ZERO, Size::new(900.0, 700.0));
        let all = all.as_widget_mut();
        let node = all.layout(&mut tree, &renderer, &limits);
        let mut look = Look::default();
        all.operate(
            &mut tree,
            Layout::new(&node),
            &renderer,
            &mut black_box(&mut look),
        );
        look.pieces
    }

    /// A program with one window, and the numbers for that window and for the
    /// menu.
    fn app() -> (App, window::Id, window::Id) {
        let [main, menu] = [window::Id::unique(), window::Id::unique()];
        let app = App {
            window: Some(main),
            ..App::default()
        };
        (app, main, menu)
    }

    /// Whoever hears the window finds each of these with a name.
    fn all_have_names(pieces: &[Piece]) {
        let pressed = |piece: &&Piece| !matches!(piece.thing.is, Is::Words);
        for piece in pieces.iter().filter(pressed) {
            assert!(!piece.name().trim().is_empty(), "no name: {piece:?}");
        }
    }

    /// The names of all pieces of this kind, in order.
    fn names(pieces: &[Piece], is: Is) -> Vec<String> {
        let these = pieces.iter().filter(|piece| piece.thing.is == is);
        these.map(Piece::name).collect()
    }

    /// A line of the menu with these choices. `now` is the one that is picked.
    fn row(label: &str, kind: Kind, choices: &[&str], now: Option<usize>) -> Row {
        let choices = choices.iter().map(|label| Pick {
            label: (*label).to_string(),
            say: format!("say {label}"),
        });
        Row {
            label: label.into(),
            kind,
            choices: choices.collect(),
            now,
            beside: None,
            about: None,
            more: None,
            aside: None,
        }
    }

    /// A menu with a line of every kind.
    fn open() -> Open {
        let rows = vec![
            row("Read answers aloud", Kind::Switch, &["Off", "On"], Some(1)),
            row("Time", Kind::Pick, &["12 hours", "24 hours"], Some(0)),
            row("Volume", Kind::Slide, &["0%", "50%", "100%"], Some(1)),
            row("Cloud", Kind::Link, &["Set it up"], None),
            row("Lock the screen", Kind::Deed, &["Lock"], None),
            row("", Kind::Deeds, &["Back up", "Go back"], None),
            row("A list of films", Kind::Chat, &["today", "Delete"], None),
            row("Updates", Kind::Opens, &["Every day"], None),
            row("Terminal History", Kind::Shows, &["See", "Delete"], None),
        ];
        let icon = Icon {
            picture: Picture::Sound(50),
            about: "Sound is at 50 percent".into(),
            press: None,
            title: String::new(),
            rows: rows[2..3].to_vec(),
            places: Vec::new(),
        };
        let tab = |name: &str| Tab {
            name: name.into(),
            title: name.into(),
            sections: vec![Section {
                title: "All".into(),
                rows: rows.clone(),
            }],
            leads: None,
            inside: None,
            note: None,
            example: None,
        };
        let menu = Menu {
            icons: vec![icon],
            tabs: vec![tab("Paco"), tab("Look")],
            ..Menu::default()
        };
        Open::new(menu, "Paco")
    }

    /// Greeting, suggestions, folder and pasted text all have a name, and
    /// there is one line to type in.
    #[test]
    fn everything_in_the_window_has_a_name() {
        let (mut app, main, _) = app();
        app.greeting = "Hello there.".into();
        app.suggestions = vec!["play some music".into()];
        app.status.folder = Some("~/Music".into());
        app.block = Some("ls\npwd".into());
        let all = seen(&app, main);
        all_have_names(&all);
        assert!(names(&all, Is::Words).contains(&"Hello there.".to_string()));
        let buttons = names(&all, Is::Button);
        for name in ["play some music", "Remove what was pasted"] {
            assert!(buttons.contains(&name.to_string()), "{name}: {buttons:?}");
        }
        assert!(buttons.iter().any(|name| name.contains("~/Music")));
        assert_eq!(names(&all, Is::Field).len(), 1);
    }

    /// The question comes before the answer, and the choices have their
    /// numbers.
    #[test]
    fn an_answer_is_read_in_the_order_it_is_shown_in() {
        let (mut app, main, _) = app();
        app.asked = "what is a kernel?".into();
        app.reply = Some(Reply {
            choices: vec![Choice::new("Tell me more", "more")],
            ..Reply::ask("The middle of the system. More?", "yes")
        });
        let all = seen(&app, main);
        all_have_names(&all);
        let words = names(&all, Is::Words);
        let at = |what: &str| words.iter().position(|word| word.starts_with(what));
        assert!(at("what is a kernel?").unwrap() < at("The middle").unwrap());
        let buttons = names(&all, Is::Button);
        assert!(buttons.contains(&"1, Tell me more".to_string()));
    }

    /// Each kind of line in the menu has the right role, and its name tells
    /// what it sets.
    #[test]
    fn every_kind_of_setting_says_what_it_is_about() {
        let (mut app, _, menu) = app();
        app.menu_window = Some(menu);
        app.settings = Some(open());
        let all = seen(&app, menu);
        all_have_names(&all);
        assert_eq!(names(&all, Is::Switch), ["Read answers aloud"]);
        assert_eq!(
            names(&all, Is::Choice),
            ["Time, 12 hours", "Time, 24 hours"]
        );
        assert_eq!(names(&all, Is::Tab), ["Paco", "Look"]);
        let slider = all.iter().find(|p| p.thing.is == Is::Slider).unwrap();
        assert_eq!(slider.name(), "Volume");
        assert_eq!(slider.thing.typed.as_ref().unwrap().0, "50%");
        let buttons = names(&all, Is::Button);
        for name in [
            "Sound is at 50 percent",
            "Cloud, Set it up",
            "Lock the screen",
            "Terminal History, See",
            "Close",
        ] {
            assert!(buttons.contains(&name.to_string()), "{name}: {buttons:?}");
        }
    }

    /// Tab gets to every button once, and then back to the line. Shift and Tab
    /// goes the other way, and what is gone can't be pressed any more.
    #[test]
    fn tab_gets_to_every_button_and_back() {
        let (mut app, main, _) = app();
        let yes = Reply::ask_back("Delete the kite plans?")
            .choice("Yes", "yes")
            .choice("No", "no");
        app.reply = Some(yes);
        let all = seen(&app, main);
        let buttons = all.iter().filter(|piece| piece.stop().is_some()).count();
        assert!(buttons > 3, "{buttons}");
        for back in [false, true] {
            let mut on = Vec::new();
            for _ in 0..=buttons {
                let _ = app.update(Message::Reached(seen(&app, main), back));
                on.push(
                    app.on_a_button
                        .as_ref()
                        .map(|stop| format!("{:?}", stop.does)),
                );
            }
            assert_eq!(on.last(), Some(&None), "{on:?}");
            let reached = on.iter().flatten().count();
            assert_eq!(reached, buttons, "{on:?}");
            assert!(
                on.iter().flatten().any(|does| does.contains("yes")),
                "{on:?}"
            );
        }
        let is_yes = |app: &App| {
            let on = app.on_a_button.as_ref();
            on.is_some_and(|stop| format!("{:?}", stop.does).contains("yes"))
        };
        while !is_yes(&app) {
            let _ = app.update(Message::Reached(seen(&app, main), false));
        }
        app.reply = Some(Reply::say("Nothing was deleted."));
        let _ = app.update(Message::PressIt(seen(&app, main)));
        assert!(app.on_a_button.is_none() && !app.busy);
    }

    /// Wherever the keys are, that is what gets read.
    #[test]
    fn the_keys_are_in_one_place_that_is_there() {
        let (mut app, main, menu) = app();
        let (update, _) = tree_of(&seen(&app, main), None);
        let focus = |update: &TreeUpdate| {
            let node = update.nodes.iter().find(|(id, _)| *id == update.focus);
            node.map(|(_, node)| (node.role(), node.label().unwrap_or_default().to_string()))
        };
        assert_eq!(focus(&update).unwrap().0, Role::MultilineTextInput);
        let _ = app.update(Message::Reached(seen(&app, main), false));
        let (update, _) = tree_of(&seen(&app, main), None);
        let on = focus(&update).unwrap();
        assert_ne!(on.0, Role::MultilineTextInput, "{on:?}");
        let _ = app.update(Message::Reached(seen(&app, main), true));
        let (update, _) = tree_of(&seen(&app, main), None);
        assert_eq!(focus(&update).unwrap().0, Role::MultilineTextInput);
        app.menu_window = Some(menu);
        let mut there = vec![At::Tabs, At::Icon(0)];
        there.extend((0..9).map(|row| At::Row(row, 0)));
        for at in there {
            let mut open = open();
            open.at = at;
            app.settings = Some(open);
            let mut both = seen(&app, main);
            let behind = both.last().unwrap().window;
            both.extend(seen(&app, menu).into_iter().map(|piece| Piece {
                window: piece.window + behind,
                ..piece
            }));
            let here = both.iter().filter(|piece| piece.thing.here);
            let here = here.filter(|piece| piece.window > behind);
            // One of them is the window itself.
            assert_eq!(here.count(), 2, "{at:?}");
            let (update, _) = tree_of(&both, None);
            assert!(focus(&update).is_some(), "{at:?}");
            assert_ne!(focus(&update).unwrap().0, Role::MultilineTextInput);
        }
    }

    /// Neither the pieces, the tree nor the news hold what was typed while a
    /// password is asked for.
    #[test]
    fn a_password_gets_out_nowhere() {
        let (mut app, main, menu) = app();
        let question = Question {
            id: 1,
            text: t!("answers.your_password").to_string(),
            hidden: true,
            password: true,
            what_for: Some("installing krita".into()),
            choices: Vec::new(),
        };
        app.busy = true;
        app.question = Some((question, std::time::Instant::now()));
        app.input = "hunter2 rocks".into();
        app.menu_window = Some(menu);
        app.settings = Some(open());
        for id in [main, menu] {
            let all = seen(&app, id);
            let secret = names(&all, Is::Secret);
            assert_eq!(secret.len(), 1);
            assert!(secret[0].contains("installing krita"), "{secret:?}");
            assert!(names(&all, Is::Field).is_empty());
            let (update, _) = tree_of(&all, None);
            let told = format!("{all:?} {update:?}");
            assert!(!told.contains("hunter"), "{told}");
        }
        let told = app.news_to_tell().join(" ");
        assert!(told.contains("krita") && !told.contains("hunter"));
    }

    /// News is told once, without the marks for code, and not at all when Paco
    /// reads aloud.
    #[test]
    fn what_came_by_itself_is_told_once() {
        let (mut app, ..) = app();
        app.reply = Some(Reply {
            details: Some((0..20).map(|i| format!("line {i}\n")).collect()),
            ..Reply::ask("```\nls\n```\nHere it is.", "yes")
        });
        let told = app.news_to_tell();
        assert_eq!(told.len(), 1);
        assert!(told[0].starts_with("ls\nHere it is.\nline 0"));
        // It asks, so all that it is about is read.
        assert!(told[0].contains("line 19") && !told[0].contains("```"));
        assert!(app.news_to_tell().is_empty());
        // Paco reads them himself then.
        app.number += 1;
        app.status.speaks = true;
        assert!(app.news_to_tell().is_empty());
    }

    /// Two buttons with the same words have two numbers, and drawn again they
    /// have the same ones.
    #[test]
    fn the_same_words_twice_are_two_things_and_stay_the_same_ones() {
        let (mut app, main, _) = app();
        app.suggestions = vec!["one".into(), "one".into()];
        let of = |app: &App| {
            let (update, does) = tree_of(&seen(app, main), None);
            let mut ids: Vec<u64> = does.keys().copied().collect();
            ids.sort_unstable();
            let mut all: Vec<_> = update.nodes.iter().map(|(id, _)| id.0).collect();
            all.sort_unstable();
            all.dedup();
            assert_eq!(all.len(), update.nodes.len());
            ids
        };
        assert_eq!(of(&app), of(&app));
    }

    /// The toolkit's own button says nothing about itself.
    #[test]
    fn every_button_in_the_window_is_one_of_these() {
        for (file, code) in [
            ("main.rs", include_str!("main.rs")),
            ("menu.rs", include_str!("menu.rs")),
            ("mic.rs", include_str!("mic.rs")),
            ("on_air.rs", include_str!("on_air.rs")),
            ("open_now.rs", include_str!("open_now.rs")),
            ("timers.rs", include_str!("timers.rs")),
            ("pictures.rs", include_str!("pictures.rs")),
        ] {
            for import in code.split("use iced::widget::").skip(1) {
                let import = import.split(';').next().unwrap();
                let rest = import.strip_prefix("button::").unwrap_or(import);
                assert!(
                    !rest.contains("button") || !import.starts_with('{'),
                    "{file}: take the button from aloud.rs"
                );
            }
            assert!(!code.contains("widget::button("), "{file}");
        }
    }
}

// END OF FILE
