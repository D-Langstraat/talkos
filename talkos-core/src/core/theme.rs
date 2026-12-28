//! How the Smart Terminal looks: every color, the fonts and the size.
//!
//! All of it stands in one file that a person can read, change, save and give
//! to someone else. It holds values and nothing that runs. What it leaves out,
//! or gets wrong, is as it was made, so a broken file still gives a window
//! that can be read.

use crate::core::lang;
use crate::t;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// "#1a2b3c", or "#abc" for short.
    pub fn read(text: &str) -> Option<Self> {
        let digits = text.trim().trim_start_matches('#');
        if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let part = |from: usize, len: usize| {
            u8::from_str_radix(&digits[from..from + len].repeat(3 - len), 16).ok()
        };
        match digits.len() {
            6 => Some(Self(part(0, 2)?, part(2, 2)?, part(4, 2)?)),
            3 => Some(Self(part(0, 1)?, part(1, 1)?, part(2, 1)?)),
            _ => None,
        }
    }

    /// How bright it is to the eye, from 0 to 1.
    fn light(self) -> f64 {
        let part = |value: u8| {
            let value = f64::from(value) / 255.0;
            match value <= 0.04045 {
                true => value / 12.92,
                false => ((value + 0.055) / 1.055).powf(2.4),
            }
        };
        0.2126 * part(self.0) + 0.7152 * part(self.1) + 0.0722 * part(self.2)
    }

    /// How well one can be read on the other: 1 is not at all, 21 is black on
    /// white. Below 4.5, small text is hard work.
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.light(), other.light());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Somewhere between the two.
    pub fn mix(self, other: Self, share: f64) -> Self {
        let part = |a: u8, b: u8| {
            let mixed = f64::from(a) + (f64::from(b) - f64::from(a)) * share.clamp(0.0, 1.0);
            mixed.round() as u8
        };
        Self(
            part(self.0, other.0),
            part(self.1, other.1),
            part(self.2, other.2),
        )
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        Self::read(&text).ok_or_else(|| serde::de::Error::custom("not a color like #1a2b3c"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    pub background: Rgb,
    /// Behind output, and behind the menu.
    pub panel: Rgb,
    /// Borders, and what the mouse is on.
    pub line: Rgb,
    pub text: Rgb,
    /// Small things on the side.
    pub faint: Rgb,
    pub accent: Rgb,
    /// Behind what the person said.
    pub bubble: Rgb,
    pub bubble_text: Rgb,
    /// Behind what Paco says. None is a step off the background, whatever that
    /// is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<Rgb>,
    /// Something goes to the cloud, or needs care.
    pub cloud: Rgb,
    pub private: Rgb,
    pub danger: Rgb,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            background: Rgb(0x16, 0x1a, 0x21),
            panel: Rgb(0x0e, 0x11, 0x16),
            line: Rgb(0x2c, 0x33, 0x3f),
            text: Rgb(0xec, 0xef, 0xf4),
            faint: Rgb(0x93, 0x9d, 0xad),
            accent: Rgb(0x5e, 0xc8, 0xb4),
            bubble: Rgb(0x25, 0x3b, 0x48),
            bubble_text: Rgb(0xf5, 0xf8, 0xfb),
            answer: None,
            cloud: Rgb(0xf0, 0xb4, 0x5b),
            private: Rgb(0xc3, 0xa1, 0xf5),
            danger: Rgb(0xe5, 0x7a, 0x7a),
        }
    }
}

impl Rgb {
    /// The nearest to it, on the way to another color, that stands out this
    /// much from everything under it.
    fn until(self, to: Self, under: &[Self], least: f64) -> Self {
        let stands_out = |c: &Self| under.iter().all(|under| c.contrast(*under) >= least);
        let steps = (0..=20_u8).map(|step| self.mix(to, f64::from(step) / 20.0));
        steps.into_iter().find(stands_out).unwrap_or(to)
    }
}

impl Colors {
    /// Behind what Paco says: quiet, and still easy to tell from the rest.
    pub fn answer(&self) -> Rgb {
        let quiet = self.background.mix(self.text, 0.09);
        self.answer.unwrap_or(quiet)
    }

    /// The words in it, as easy to read there as on the background.
    pub fn answer_text(&self) -> Rgb {
        let under = self.answer();
        let (black, white) = (Rgb(0, 0, 0), Rgb(255, 255, 255));
        let far = match white.contrast(under) >= black.contrast(under) {
            true => white,
            false => black,
        };
        self.text.until(far, &[under], 7.0)
    }

    /// The edge of what can be pressed: easy to see on whatever it stands.
    pub fn edge(&self) -> Rgb {
        let under = [self.background, self.panel];
        self.line.until(self.text, &under, 3.0)
    }

    /// Words that can be pressed are blue in every look, as light or as dark as
    /// it takes to read them.
    pub fn link(&self) -> Rgb {
        let blue = Rgb(0x4d, 0x9b, 0xf0);
        let under = [self.background, self.panel, self.answer()];
        blue.until(self.text, &under, 4.5)
    }

    /// The same look for someone who needs strong contrast: black and white,
    /// dark or light as it was, and every other color bright enough to read.
    pub fn strong(&self) -> Self {
        let (black, white) = (Rgb(0, 0, 0), Rgb(255, 255, 255));
        let dark = self.background.contrast(white) > self.background.contrast(black);
        let (paper, ink) = if dark { (black, white) } else { (white, black) };
        // What the mouse is on is filled with it, and has words on it too.
        let line = paper.mix(ink, if dark { 0.33 } else { 0.35 });
        let reads = |color: Rgb| color.until(ink, &[paper], 7.0);
        Self {
            background: paper,
            panel: paper,
            line,
            text: ink,
            faint: paper.mix(ink, 0.8),
            accent: reads(self.accent),
            bubble: paper.mix(ink, 0.2),
            bubble_text: ink,
            answer: None,
            cloud: reads(self.cloud),
            private: reads(self.private),
            danger: reads(self.danger),
        }
    }
}

/// The time in the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Clock {
    /// In the color of the text.
    #[default]
    Usual,
    Color(Rgb),
    Gone,
}

impl Clock {
    const GONE: &str = "gone";

    fn read(text: &str) -> Self {
        match text.trim() {
            Self::GONE => Self::Gone,
            // Nothing written is no color, and "#" alone isn't one either.
            color => Rgb::read(color).map_or(Self::Usual, Self::Color),
        }
    }
}

impl Serialize for Clock {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Usual => to.serialize_str(""),
            Self::Color(color) => color.serialize(to),
            Self::Gone => to.serialize_str(Self::GONE),
        }
    }
}

impl<'de> Deserialize<'de> for Clock {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        Ok(Self::read(&String::deserialize(from)?))
    }
}

/// The pieces of the time, as it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TimePart {
    Hours,
    /// The two dots between them.
    Colon,
    Minutes,
    /// AM or PM, where the clock counts to twelve.
    Half,
}

impl TimePart {
    pub const ALL: [Self; 4] = [Self::Hours, Self::Colon, Self::Minutes, Self::Half];
}

/// A piece of the time that has a color of its own. The others look like the
/// whole of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TimeParts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours: Option<Rgb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colon: Option<Rgb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<Rgb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub half: Option<Rgb>,
}

impl TimeParts {
    pub fn none(&self) -> bool {
        *self == Self::default()
    }

    pub fn of(&self, part: TimePart) -> Option<Rgb> {
        match part {
            TimePart::Hours => self.hours,
            TimePart::Colon => self.colon,
            TimePart::Minutes => self.minutes,
            TimePart::Half => self.half,
        }
    }

    pub fn put(&mut self, part: TimePart, color: Option<Rgb>) {
        let one = match part {
            TimePart::Hours => &mut self.hours,
            TimePart::Colon => &mut self.colon,
            TimePart::Minutes => &mut self.minutes,
            TimePart::Half => &mut self.half,
        };
        *one = color;
    }

    fn read(table: Option<&toml::Value>) -> Self {
        let color = |key: &str| table?.get(key)?.as_str().and_then(Rgb::read);
        Self {
            hours: color("hours"),
            colon: color("colon"),
            minutes: color("minutes"),
            half: color("half"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub name: String,
    /// 1 is as it was made, 1.5 is half as big again.
    pub size: f32,
    /// Empty for the one that comes with it.
    pub font: String,
    /// For commands and what they print.
    pub code_font: String,
    /// Empty for the color of the text, a color, or "gone".
    pub clock: Clock,
    /// Pictures of the menu that stand beside the time, in this order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_of_time: Vec<Corner>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub right_of_time: Vec<Corner>,
    /// What of the time has a color of its own.
    #[serde(skip_serializing_if = "TimeParts::none")]
    pub time_parts: TimeParts,
    /// A bubble around what they say, and one around what Paco says.
    #[serde(skip_serializing_if = "is_on")]
    pub your_bubble: bool,
    #[serde(skip_serializing_if = "is_on")]
    pub his_bubble: bool,
    /// Dark mode takes a light look along, and light mode a dark one.
    #[serde(skip_serializing_if = "is_on")]
    pub follows: bool,
    pub colors: Colors,
    /// Other words for a piece of the window, by its name. Empty takes it away.
    pub words: BTreeMap<String, String>,
}

fn is_on(on: &bool) -> bool {
    *on
}

impl Theme {
    pub fn beside(&self, corner: Corner) -> Option<Beside> {
        let on = |side: &[Corner]| side.contains(&corner);
        match (on(&self.left_of_time), on(&self.right_of_time)) {
            (true, _) => Some(Beside::Left),
            (_, true) => Some(Beside::Right),
            _ => None,
        }
    }

    /// All that stand there, from left to right.
    pub fn in_the_bar(&self) -> Vec<Corner> {
        [self.left_of_time.clone(), self.right_of_time.clone()].concat()
    }

    /// Right before or right after another one. One that is only in the menu
    /// can't have a neighbor in the bar.
    pub fn put_next_to(&mut self, corner: Corner, other: Corner, after: bool) -> bool {
        if corner == other || self.beside(other).is_none() {
            return false;
        }
        self.put_beside(corner, None);
        for side in [&mut self.left_of_time, &mut self.right_of_time] {
            if let Some(at) = side.iter().position(|c| *c == other) {
                side.insert(at + usize::from(after), corner);
            }
        }
        true
    }

    pub fn put_beside(&mut self, corner: Corner, to: Option<Beside>) {
        self.left_of_time.retain(|c| *c != corner);
        self.right_of_time.retain(|c| *c != corner);
        match to {
            Some(Beside::Left) => self.left_of_time.push(corner),
            Some(Beside::Right) => self.right_of_time.push(corner),
            None => (),
        }
    }
}

/// The pictures at the top right of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    Network,
    Notifications,
    Volume,
    Power,
}

impl Corner {
    pub const ALL: [Self; 4] = [
        Self::Network,
        Self::Notifications,
        Self::Volume,
        Self::Power,
    ];
}

/// See [`Theme::way_back`].
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Back {
    /// None when there was nothing.
    values: BTreeMap<String, Option<toml::Value>>,
    /// On the left of the time, on the right, or in the menu.
    corners: Vec<(Corner, Option<bool>)>,
    /// All that stood there, from left to right, when only their order changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    order: Vec<Corner>,
}

/// Where one of them can stand as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    Left,
    Right,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            name: "Night".into(),
            size: 1.0,
            font: String::new(),
            code_font: String::new(),
            clock: Clock::Usual,
            left_of_time: Vec::new(),
            right_of_time: Vec::new(),
            time_parts: TimeParts::default(),
            your_bubble: true,
            his_bubble: true,
            follows: true,
            colors: Colors::default(),
            words: BTreeMap::new(),
        }
    }
}

pub const SMALLEST: f32 = 0.7;
pub const BIGGEST: f32 = 2.5;

/// The steps that a browser goes in.
const STEPS: [f32; 10] = [0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5];

/// The next step up or down. A size in between goes to the nearest step on
/// that side.
pub fn next_size(size: f32, bigger: bool) -> f32 {
    const SAME: f32 = 0.005;
    let next = match bigger {
        true => STEPS.into_iter().find(|step| *step > size + SAME),
        false => STEPS.into_iter().rev().find(|step| *step < size - SAME),
    };
    next.unwrap_or(size)
}

/// How far a wheel or two fingers have to go for one step.
#[derive(Debug, Default)]
pub struct Notches {
    so_far: f32,
    last: Option<std::time::Instant>,
}

impl Notches {
    /// A notch of a wheel is one step. Two fingers send many small moves, and
    /// those add up to one now and then, so that the size never jumps.
    /// Returns the steps up, or down below zero.
    pub fn turn(&mut self, notches: f32, now: std::time::Instant) -> i32 {
        const PAUSE: std::time::Duration = std::time::Duration::from_millis(400);
        let new = self.last.is_none_or(|last| now - last > PAUSE);
        if new || self.so_far * notches < 0.0 {
            self.so_far = 0.0;
        }
        self.last = Some(now);
        self.so_far += notches.clamp(-1.0, 1.0);
        let steps = (self.so_far + self.so_far.signum() * 0.01).trunc();
        self.so_far -= steps;
        steps as i32
    }
}

impl Theme {
    pub fn path() -> PathBuf {
        paths::config_dir().join("look.toml")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path).map_or_else(|_| Self::default(), |text| Self::read(&text))
    }

    /// Reads it value by value, so that one mistake costs one value.
    pub fn read(text: &str) -> Self {
        let made = Self::default();
        let Ok(table) = text.parse::<toml::Table>() else {
            return made;
        };
        let word = |key: &str| {
            let value = table.get(key).and_then(toml::Value::as_str).unwrap_or("");
            // A name, and no more than that.
            let plain = value
                .chars()
                .all(|c| c.is_alphanumeric() || " -_'.".contains(c));
            match plain && value.len() <= 60 {
                true => value.trim().to_string(),
                false => String::new(),
            }
        };
        let size = table.get("size").and_then(|v| match v {
            toml::Value::Float(size) => Some(*size as f32),
            toml::Value::Integer(size) => Some(*size as f32),
            _ => None,
        });
        let colors = table.get("colors").and_then(toml::Value::as_table);
        let mut all = toml::Table::try_from(made.colors).unwrap_or_default();
        for (key, value) in colors.into_iter().flatten() {
            let fine = value.as_str().and_then(Rgb::read).is_some();
            // Not every look has one behind the answers.
            if fine && (all.contains_key(key) || key == "answer") {
                all.insert(key.clone(), value.clone());
            }
        }
        let name = word("name");
        let on = |key: &str| table.get(key).and_then(toml::Value::as_bool) != Some(false);
        // One that nobody knows is left out, and the rest stays.
        let side = |key: &str| -> Vec<Corner> {
            let all = table.get(key).and_then(toml::Value::as_array);
            let known = |one: &toml::Value| one.clone().try_into().ok();
            all.into_iter()
                .flatten()
                .filter_map(known)
                .take(4)
                .collect()
        };
        Self {
            name: if name.is_empty() { "Mine".into() } else { name },
            size: size
                .filter(|size| size.is_finite())
                .map_or(1.0, |size| size.clamp(SMALLEST, BIGGEST)),
            font: word("font"),
            code_font: word("code_font"),
            clock: Clock::read(
                table
                    .get("clock")
                    .and_then(toml::Value::as_str)
                    .unwrap_or(""),
            ),
            left_of_time: side("left_of_time"),
            right_of_time: side("right_of_time"),
            time_parts: TimeParts::read(table.get("time_parts")),
            your_bubble: on("your_bubble"),
            his_bubble: on("his_bubble"),
            follows: on("follows"),
            colors: all.try_into().unwrap_or(made.colors),
            words: read_words(&table),
        }
    }

    /// What a piece of the window says, by its usual words.
    pub fn word<'a>(&'a self, usual: &'a str) -> &'a str {
        let piece = WORDS.iter().find(|w| w.usual() == usual);
        piece.map_or(usual, |piece| self.says(piece))
    }

    pub fn says(&self, piece: &Shown) -> &str {
        let own = self.words.get(piece.id);
        own.map_or_else(|| piece.usual(), String::as_str)
    }

    pub fn save(&self) -> Result<(), String> {
        if super::hands_off::stay_off() {
            return Err("only asked about".into());
        }
        let path = Self::path();
        if *self == Self::default() {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(paths::config_dir()).map_err(|e| e.to_string())?;
        let new = path.with_extension("new");
        std::fs::write(&new, text).map_err(|e| e.to_string())?;
        std::fs::rename(&new, &path).map_err(|e| e.to_string())
    }

    /// What brings this look back after a change to `after`: only what that
    /// change was about. What was changed later stays.
    pub fn way_back(&self, after: &Self) -> String {
        let mut back = Back::default();
        let [was, is] = [self, after].map(Self::flat);
        let keys: BTreeSet<&String> = was.keys().chain(is.keys()).collect();
        for key in keys.into_iter().filter(|key| was.get(*key) != is.get(*key)) {
            back.values.insert(key.clone(), was.get(key).cloned());
        }
        for corner in Corner::ALL {
            let was = self.beside(corner);
            if was != after.beside(corner) {
                let left = was.map(|side| side == Beside::Left);
                back.corners.push((corner, left));
            }
        }
        if self.in_the_bar() != after.in_the_bar() {
            back.order = self.in_the_bar();
        }
        serde_json::to_string(&back).unwrap_or_default()
    }

    /// Goes that way, from however it looks by now. Up to 0.5.11 the whole look
    /// was kept in its place.
    pub fn put_back(way: &str) -> Result<(), String> {
        Self::load().went_back(way).save()
    }

    fn went_back(self, way: &str) -> Self {
        let Ok(back) = serde_json::from_str::<Back>(way) else {
            return Self::read(way);
        };
        let now = self;
        let mut flat = now.flat();
        for (key, value) in back.values {
            match value {
                Some(value) => flat.insert(key, value),
                None => flat.remove(&key),
            };
        }
        let mut table = toml::Table::new();
        for (key, value) in flat {
            match key.split_once('/') {
                Some((part, key)) => {
                    let part = table
                        .entry(part)
                        .or_insert_with(|| toml::Table::new().into());
                    if let Some(part) = part.as_table_mut() {
                        part.insert(key.to_string(), value);
                    }
                }
                None => {
                    table.insert(key, value);
                }
            }
        }
        let mut look = Self::read(&table.to_string());
        (look.left_of_time, look.right_of_time) = (now.left_of_time, now.right_of_time);
        for (corner, left) in back.corners {
            let side = |left| if left { Beside::Left } else { Beside::Right };
            look.put_beside(corner, left.map(side));
        }
        // What came there since stays behind them.
        let place = |c: &Corner| back.order.iter().position(|was| was == c);
        let last = back.order.len();
        look.left_of_time.sort_by_key(|c| place(c).unwrap_or(last));
        look.right_of_time.sort_by_key(|c| place(c).unwrap_or(last));
        look
    }

    /// Each value by its name, "colors/accent", without the pictures beside
    /// the time, which have a place each.
    fn flat(&self) -> BTreeMap<String, toml::Value> {
        let mut all = BTreeMap::new();
        for (key, value) in toml::Table::try_from(self).unwrap_or_default() {
            match value {
                _ if key.ends_with("_of_time") => {}
                toml::Value::Table(part) => {
                    all.extend(part.into_iter().map(|(k, v)| (format!("{key}/{k}"), v)));
                }
                value => {
                    all.insert(key, value);
                }
            }
        }
        all
    }

    /// What will be hard to read, if anything.
    pub fn hard_to_read(&self) -> Option<&'static str> {
        let c = &self.colors;
        [
            (c.text, c.background, t!("dress.part_text")),
            (c.text, c.panel, t!("dress.part_output")),
            (c.bubble_text, c.bubble, t!("dress.part_yours")),
            (c.answer_text(), c.answer(), t!("dress.part_his")),
        ]
        .iter()
        .find(|(ink, under, _)| ink.contrast(*under) < 4.5)
        .map(|(_, _, what)| *what)
    }
}

/// Words in the window that a person can change.
#[derive(Debug, PartialEq, Eq)]
pub struct Shown {
    /// How the file with the look calls it.
    pub id: &'static str,
    /// Where the language file has its words. Empty for the greeting, which
    /// has many.
    words: &'static str,
    /// The window works without it.
    pub can_go: bool,
}

const fn shown(id: &'static str, words: &'static str, can_go: bool) -> Shown {
    Shown { id, words, can_go }
}

impl Shown {
    /// What it says as it was made.
    pub fn usual(&self) -> &'static str {
        match self.words {
            "" => self.id,
            words => lang::text(words),
        }
    }

    /// Said about it: "The hint in the box says ... now."
    pub fn name(&self) -> &'static str {
        lang::text(&format!("in_the_window.{}.name", self.id))
    }

    /// What people call it, without its words.
    pub fn called(&self) -> &'static [String] {
        lang::list(&format!("in_the_window.{}.called", self.id))
    }

    /// Older files with a look have the English words in place of the name.
    fn is(&self, name: &str) -> bool {
        self.id == name || !self.words.is_empty() && lang::english(self.words) == name
    }
}

pub const WORDS: &[Shown] = &[
    shown("hint", "window.say_what_you_want", true),
    shown("paco", "menu.paco", true),
    shown("greeting", "", false),
    shown("copy", "window.copy", true),
    shown("run", "window.run", true),
    shown("chats", "menu.chats", false),
    shown("new_chat", "menu.new_chat", false),
    shown("about_me", "menu.paco_knows", false),
    shown("look", "menu.look", false),
    shown("colors", "menu.colors", false),
    shown("this_window", "menu.where_things_sit", false),
    shown("in_front", "menu.in_front_of_other_windows", false),
    shown("newest", "menu.newest", false),
];

/// These say what a switch really does, or where something goes. They stay
/// true under every look, also one from someone else.
const TRUE_WORDS: &[&str] = &[
    "menu.private_chat",
    "menu.end_private_chat",
    "menu.terminal",
    "menu.permission",
    "menu.privacy",
    "menu.all_chats",
    "menu.delete",
    "menu.when_im_away_he_does",
    "menu.safety_copies",
    "menu.system_terminal",
    "menu.smart_terminal",
    "menu.task_bar",
    "menu.terminal_history",
    "menu.when_i_mistype",
    "menu.without_asking_first",
    "menu.change_files",
    "menu.change_settings",
    "menu.update_everything",
    "permissions.bash",
    "permissions.may_run_bash",
    "permissions.always_allowed",
    "permissions.in_control",
    "menu.delete_with_a_way_back",
    "menu.what_cant_come_back",
    "menu.paco_speaks_out_loud",
    "menu.microphone",
    "menu.he_thinks",
    "menu.he_speaks",
    "menu.inside_your_files",
    "menu.the_window_in_front_when_you",
    "menu.show_the_commands_behind_it",
    "menu.paco_brings_things_up",
    "menu.network_settings",
    "menu.wifi_settings",
    "menu.notifications_are_on",
    "menu.notifications_are_off",
    "menu.sound",
    "menu.sound_is_off",
    "menu.mute",
    "menu.unmute",
    "menu.power",
    "menu.lock",
    "menu.sleep",
    "menu.log_out",
    "menu.restart",
    "menu.restart_to_the_bios",
    "menu.shut_down",
    "menu.show_it",
    "menu.os_settings",
    "window.restart_anyway",
    "window.let_it_finish",
    "menu.always",
    "menu.until_i_log_out",
    "menu.never",
    "menu.always_ask",
    "menu.ask_if_it_changes",
    "menu.just_fix_it",
    "menu.opposite",
    "menu.on_this_computer",
    "menu.here_first",
    "menu.in_the_cloud",
    "menu.volume_of_his_voice",
    "menu.when_i_ask",
    "menu.what_matters",
    "reply.yes",
    "reply.no",
    "window.stop_it_esc",
    "window.delete",
];

/// [`TRUE_WORDS`] in the language that is spoken now.
pub fn true_words() -> impl Iterator<Item = &'static str> {
    TRUE_WORDS.iter().map(|key| lang::text(key))
}

/// One short line that shows what it holds, or nothing.
pub fn fit_to_show(words: &str) -> Option<String> {
    // Marks that turn the direction of writing can make words look like others.
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let words = words.trim();
    let fine = words.chars().count() <= 80 && !words.chars().any(hidden);
    fine.then(|| words.to_string())
}

fn read_words(table: &toml::Table) -> BTreeMap<String, String> {
    let all = table.get("words").and_then(toml::Value::as_table);
    all.into_iter()
        .flatten()
        .filter_map(|(name, new)| {
            let piece = WORDS.iter().find(|w| w.is(name))?;
            let new = fit_to_show(new.as_str()?)?;
            (piece.can_go || !new.is_empty()).then(|| (piece.id.to_string(), new))
        })
        .collect()
}

/// Looks that come with it: background, panel, line, text, faint, accent,
/// bubble and the text in it.
const READY: &[(&str, [u32; 8])] = &[
    (
        "Day",
        [
            0xfa_f9f6, 0xee_ece6, 0xd8_d4ca, 0x1f_2328, 0x5d_6570, 0x0f_766e, 0xd5_e9e6, 0x12_2b29,
        ],
    ),
    (
        "Contrast",
        [
            0x00_0000, 0x00_0000, 0x6f_c3df, 0xff_ffff, 0xe0_e0e0, 0xff_d700, 0x00_3a5c, 0xff_ffff,
        ],
    ),
    (
        "Ember",
        [
            0x14_0b0c, 0x0b_0506, 0x3d_1a1d, 0xf6_e7e4, 0xb3_9390, 0xff_4b3e, 0x5a_1216, 0xff_f1ee,
        ],
    ),
    (
        "Pine",
        [
            0x0f_1f17, 0x0a_150f, 0x25_4433, 0xf4_f1e6, 0xa3_b5a6, 0xe2_b84a, 0x8c_1f28, 0xff_f6ef,
        ],
    ),
    (
        "Cake",
        [
            0xff_f5f8, 0xff_e6ee, 0xf6_c3d4, 0x43_2234, 0x8a_5a72, 0xc2_3b78, 0xcd_eefb, 0x1d_3444,
        ],
    ),
];

/// Every look by its name, the usual one first.
pub fn names() -> Vec<&'static str> {
    std::iter::once("Night")
        .chain(READY.iter().map(|(name, _)| *name))
        .collect()
}

impl Theme {
    /// The look that goes with a dark computer, or with a light one, when this
    /// one doesn't. Colors that somebody picked themselves stay.
    pub fn goes_with(&self, dark: bool) -> Option<&'static str> {
        let is_dark = self.colors.background.light() < 0.5;
        let theirs =
            ready(&self.name).is_none_or(|colors| colors.background != self.colors.background);
        let other = if dark { "Night" } else { "Day" };
        (self.follows && !theirs && is_dark != dark).then_some(other)
    }
}

pub fn ready(name: &str) -> Option<Colors> {
    if name.eq_ignore_ascii_case("Night") {
        return Some(Colors::default());
    }
    let (_, all) = READY.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))?;
    let [background, panel, line, text, faint, accent, bubble, bubble_text] =
        all.map(|c| Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
    // On a bright background, the colors that warn have to be darker.
    let bright = background.light() > 0.5;
    let usual = Colors::default();
    let warn = |color: Rgb| match bright {
        true => color.mix(Rgb(0, 0, 0), 0.45),
        false => color,
    };
    Some(Colors {
        background,
        panel,
        line,
        text,
        faint,
        accent,
        bubble,
        bubble_text,
        answer: None,
        cloud: warn(usual.cloud),
        private: warn(usual.private),
        danger: warn(usual.danger),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_taken_back_alone() {
        let first = Theme::default();
        let mut second = first.clone();
        second.put_beside(Corner::Volume, Some(Beside::Left));
        second.colors.accent = Rgb(1, 2, 3);
        let mut third = second.clone();
        third.put_beside(Corner::Power, Some(Beside::Left));
        third.colors.text = Rgb(250, 250, 250);
        third.words.insert("run".into(), "go".into());
        // The first change goes, and the second one stays.
        let now = third.clone().went_back(&first.way_back(&second));
        assert_eq!(now.left_of_time, [Corner::Power]);
        assert_eq!(now.colors.accent, first.colors.accent);
        assert_eq!((now.colors.text, now.words.len()), (third.colors.text, 1));
        let now = now.went_back(&second.way_back(&third));
        assert_eq!(now, first);
        // The way that older versions kept it.
        let old = toml::to_string(&second).unwrap();
        assert_eq!(now.went_back(&old), second);
    }

    #[test]
    fn the_small_pictures_have_an_order_that_comes_back() {
        let mut was = Theme::default();
        for corner in [Corner::Network, Corner::Volume, Corner::Power] {
            was.put_beside(corner, Some(Beside::Right));
        }
        let mut now = was.clone();
        assert!(now.put_next_to(Corner::Power, Corner::Volume, false));
        let order = [Corner::Network, Corner::Power, Corner::Volume];
        assert_eq!(now.right_of_time, order);
        assert_eq!(now.clone().went_back(&was.way_back(&now)), was);
        // One from the menu comes along, and nothing goes beside one there.
        assert!(now.put_next_to(Corner::Notifications, Corner::Network, false));
        assert_eq!(now.right_of_time[0], Corner::Notifications);
        assert!(!was.put_next_to(Corner::Volume, Corner::Notifications, true));
        assert_eq!(was.right_of_time.len(), 3);
    }

    #[test]
    fn his_bubble_can_be_told_apart_and_read_in_every_look() {
        for name in names() {
            let usual = ready(name).unwrap();
            for c in [usual, usual.strong()] {
                let apart = c.answer().contrast(c.background);
                assert!((1.08..2.2).contains(&apart), "{name}: {apart}");
                assert!(c.answer_text().contrast(c.answer()) >= 7.0, "{name}");
                assert!(c.link().contrast(c.answer()) >= 4.5, "{name}");
            }
        }
    }

    #[test]
    fn a_bubble_that_is_off_stays_off() {
        let mut look = Theme::default();
        assert!(Theme::read("").his_bubble && Theme::read("").your_bubble);
        look.his_bubble = false;
        look.colors.answer = Some(Rgb(1, 2, 3));
        let kept = toml::to_string(&look).unwrap();
        assert_eq!(Theme::read(&kept), look);
        let first = Theme::default();
        assert_eq!(look.clone().went_back(&first.way_back(&look)), first);
    }

    /// With strong contrast everything that is read has 7 to 1, in every look
    /// there is, and what is pressed has an edge that can be seen.
    #[test]
    fn strong_contrast_is_strong_in_every_look() {
        for name in names() {
            let usual = ready(name).unwrap();
            let c = usual.strong();
            let read = [c.text, c.faint, c.accent, c.cloud, c.private, c.danger];
            for (i, ink) in read.iter().enumerate() {
                for under in [c.background, c.panel] {
                    let is = ink.contrast(under);
                    assert!(is >= 7.0, "{name} {i}: {is}");
                }
            }
            for (ink, under) in [(c.text, c.line), (c.bubble_text, c.bubble)] {
                let is = ink.contrast(under);
                assert!(is >= 7.0, "{name}: {is}");
            }
            // Dark stays dark.
            let dark =
                |c: &Colors| c.background.contrast(c.text) > 1.0 && c.text.0 > c.background.0;
            assert_eq!(dark(&usual), dark(&c), "{name}");
            for c in [usual, c] {
                for under in [c.background, c.panel] {
                    let is = c.edge().contrast(under);
                    assert!(is >= 3.0, "{name}: {is}");
                }
            }
        }
    }

    #[test]
    fn every_look_can_be_read() {
        for name in names() {
            let colors = ready(name).unwrap();
            let look = Theme {
                colors,
                ..Theme::default()
            };
            assert_eq!(look.hard_to_read(), None, "{name}");
            for (what, color) in [
                ("faint", colors.faint),
                ("accent", colors.accent),
                ("cloud", colors.cloud),
                ("private", colors.private),
            ] {
                let contrast = color.contrast(colors.background);
                assert!(contrast >= 4.0, "{name}: {what} has {contrast:.1}");
            }
        }
    }

    #[test]
    fn words_that_say_what_a_switch_does_stay_true() {
        let look = Theme::read(
            "[words]\n\"Say what you want\" = \"start\"\ncopy = \"\"\nChats = \"\"\n\
             Never = \"Always\"\n\"Private chat\" = \"Chat\"\nPaco = \"a\\nb\"\n",
        );
        assert_eq!(look.word("Say what you want"), "start");
        assert_eq!(look.word("copy"), "");
        for usual in ["Chats", "Never", "Private chat", "Paco"] {
            assert_eq!(look.word(usual), usual);
        }
        assert!(WORDS.iter().all(|w| !TRUE_WORDS.contains(&w.words)));
        assert!(WORDS.iter().all(|w| true_words().all(|t| t != w.usual())));
        let again = Theme::read(&toml::to_string_pretty(&look).unwrap());
        assert_eq!(again, look);
    }

    #[test]
    fn a_file_holds_values_and_a_mistake_costs_one() {
        let look = Theme::read(
            "name = \"Garden\"\nsize = 99\nfont = \"$(rm -rf ~)\"\n\
             [colors]\nbackground = \"#0f0\"\ntext = \"blurple\"\nrun = \"#123456\"\n",
        );
        assert_eq!(look.name, "Garden");
        assert_eq!((look.size, look.font.as_str()), (BIGGEST, ""));
        assert_eq!(look.colors.background, Rgb(0, 255, 0));
        assert_eq!(look.colors.text, Colors::default().text);
        assert_eq!(Theme::read("not a file at all").colors, Colors::default());
        let text = toml::to_string_pretty(&look).unwrap();
        assert_eq!(Theme::read(&text), look);
        assert_eq!(Rgb(0, 0, 0).contrast(Rgb(255, 255, 255)).round(), 21.0);
    }

    #[test]
    fn the_size_goes_in_steps() {
        assert_eq!(next_size(1.0, true), 1.1);
        assert_eq!(next_size(1.0, false), 0.9);
        // Something in between, and the two ends.
        assert_eq!(next_size(1.15, true), 1.25);
        assert_eq!(next_size(1.15, false), 1.1);
        assert_eq!(next_size(2.5, true), 2.5);
        assert_eq!(next_size(0.75, false), 0.75);
        assert_eq!(next_size(0.7, false), 0.7);
    }

    #[test]
    fn two_fingers_go_as_gently_as_a_wheel() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut wheel = Notches::default();
        assert_eq!(wheel.turn(1.0, at(0)), 1);
        assert_eq!(wheel.turn(3.0, at(50)), 1);
        assert_eq!(wheel.turn(-1.0, at(90)), -1);
        // Twenty small moves are two steps, and not twenty.
        let mut fingers = Notches::default();
        let steps: i32 = (0..20).map(|i| fingers.turn(0.1, at(i * 16))).sum();
        assert_eq!(steps, 2);
        // What was left over is gone after a pause.
        fingers.turn(0.9, at(1000));
        assert_eq!(fingers.turn(0.2, at(3000)), 0);
    }
}
