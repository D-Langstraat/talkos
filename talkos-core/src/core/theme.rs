// ============================================================================
// File: talkos-core/src/core/theme.rs
// Module: Look of the Window
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// How the Smart Terminal looks: every color, the fonts and the size, and
// which words a person can change.
//
//   - One file: all of it stands in look.toml in the settings folder. A
//     person can read, change, save and give it to someone else. It holds
//     values and nothing that runs.
//   - Mistakes are cheap: what the file leaves out, or gets wrong, is as it
//     was made. A broken file still gives a window that can be read.
//   - A way back: every change can be taken back alone, without losing what
//     was changed later (see Theme::way_back).
//   - How it fits in: the assistant changes the look when someone asks for
//     it, and talkos-overlay draws the window with it.
//   - Limits: words that say what a switch does can not be changed (see
//     TRUE_WORDS).
// ============================================================================

use crate::core::lang;
use crate::t;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::paths;

// ============================================================================
// Public API: Colors
// ============================================================================

/// A color as red, green and blue, each from 0 to 255.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Returns the color for "#1a2b3c", or "#abc" for short, and None for
    /// anything else.
    pub fn read(text: &str) -> Option<Self> {
        let digits = text.trim().trim_start_matches('#');
        if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        // `len` is 1 or 2 digits. A single digit is written twice, so "a" means
        // "aa".
        let part = |from: usize, len: usize| {
            u8::from_str_radix(&digits[from..from + len].repeat(3 - len), 16).ok()
        };
        match digits.len() {
            6 => Some(Self(part(0, 2)?, part(2, 2)?, part(4, 2)?)),
            3 => Some(Self(part(0, 1)?, part(1, 1)?, part(2, 1)?)),
            _ => None,
        }
    }

    /// Returns how bright it is to the eye, from 0 to 1.
    ///
    /// The numbers come from the web guidelines for readable text (WCAG). Screens
    /// do not store light evenly, so each part is first turned into real light.
    /// Then green counts most and blue least, as in the eye.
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

    /// Returns how well one can be read on the other: 1 is not at all, 21 is black
    /// on white. Below 4.5, small text is hard work.
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.light(), other.light());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Returns a color between the two. `share` goes from 0 for this one to 1 for
    /// the other.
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
    /// Writes the color as text, like "#1a2b3c".
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    /// Reads the color from text. Text that is no color gives an error.
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        Self::read(&text).ok_or_else(|| serde::de::Error::custom("not a color like #1a2b3c"))
    }
}

/// Every color of the window. A color that is missing in the file is the usual
/// one.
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
    /// Returns the colors of the look "Night", which TalkOS starts with.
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
    /// Returns the nearest color to it, on the way to another one, that stands out
    /// enough from everything under it.
    ///
    /// `under` holds the colors behind it, `least` is the contrast it needs. If no
    /// step on the way is enough, the result is `to`.
    fn until(self, to: Self, under: &[Self], least: f64) -> Self {
        let stands_out = |c: &Self| under.iter().all(|under| c.contrast(*under) >= least);
        let steps = (0..=20_u8).map(|step| self.mix(to, f64::from(step) / 20.0));
        steps.into_iter().find(stands_out).unwrap_or(to)
    }
}

impl Colors {
    /// Returns the color behind what Paco says. If the look has none of its own,
    /// it is quiet, and still easy to tell from the rest.
    pub fn answer(&self) -> Rgb {
        let quiet = self.background.mix(self.text, 0.09);
        self.answer.unwrap_or(quiet)
    }

    /// Returns the color of the words in Paco's bubble. It is the text color,
    /// moved toward black or white until it is easy to read there.
    pub fn answer_text(&self) -> Rgb {
        let under = self.answer();
        let (black, white) = (Rgb(0, 0, 0), Rgb(255, 255, 255));
        let far = match white.contrast(under) >= black.contrast(under) {
            true => white,
            false => black,
        };
        self.text.until(far, &[under], 7.0)
    }

    /// Returns the color for the edge of what can be pressed. It is easy to see on
    /// the background and on the panel.
    pub fn edge(&self) -> Rgb {
        let under = [self.background, self.panel];
        self.line.until(self.text, &under, 3.0)
    }

    /// Returns the color of words that can be pressed. They are blue in every
    /// look, as light or as dark as it takes to read them.
    pub fn link(&self) -> Rgb {
        let blue = Rgb(0x4d, 0x9b, 0xf0);
        let under = [self.background, self.panel, self.answer()];
        blue.until(self.text, &under, 4.5)
    }

    /// Returns the same look for someone who needs strong contrast: black and
    /// white, dark or light as it was, and every other color bright enough to read.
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

// ============================================================================
// Public API: The Time in the Bar
// ============================================================================

/// How the time in the bar looks. In the file it is one text: empty, a color,
/// or "gone".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Clock {
    /// In the color of the text.
    #[default]
    Usual,
    /// In a color of its own.
    Color(Rgb),
    /// Not shown.
    Gone,
}

impl Clock {
    /// The word in the file for a time that is not shown.
    const GONE: &str = "gone";

    /// Returns what the text in the file means. A text that is no color counts
    /// as nothing written.
    fn read(text: &str) -> Self {
        match text.trim() {
            Self::GONE => Self::Gone,
            // Nothing written is no color, and "#" alone isn't one either.
            color => Rgb::read(color).map_or(Self::Usual, Self::Color),
        }
    }
}

impl Serialize for Clock {
    /// Writes it as the text that `read` understands.
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Usual => to.serialize_str(""),
            Self::Color(color) => color.serialize(to),
            Self::Gone => to.serialize_str(Self::GONE),
        }
    }
}

impl<'de> Deserialize<'de> for Clock {
    /// Reads it from text. Only something that is no text at all is an error.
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
    /// All pieces, in the order they are written.
    pub const ALL: [Self; 4] = [Self::Hours, Self::Colon, Self::Minutes, Self::Half];
}

/// The colors for single pieces of the time. A piece without one looks like
/// the whole of it.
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
    /// Returns true if no piece has a color of its own. Then the file leaves
    /// out this whole part.
    pub fn none(&self) -> bool {
        *self == Self::default()
    }

    /// Returns the own color of a piece, or None if it has none.
    pub fn of(&self, part: TimePart) -> Option<Rgb> {
        match part {
            TimePart::Hours => self.hours,
            TimePart::Colon => self.colon,
            TimePart::Minutes => self.minutes,
            TimePart::Half => self.half,
        }
    }

    /// Gives a piece a color of its own, or takes it away with None.
    pub fn put(&mut self, part: TimePart, color: Option<Rgb>) {
        let one = match part {
            TimePart::Hours => &mut self.hours,
            TimePart::Colon => &mut self.colon,
            TimePart::Minutes => &mut self.minutes,
            TimePart::Half => &mut self.half,
        };
        *one = color;
    }

    /// Returns the colors from that part of the file. A color that is missing
    /// or wrong is None, and the others stay.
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

// ============================================================================
// Public API: The Look
// ============================================================================

/// A whole look: what the file holds, and what the window is drawn from.
///
/// Values that are as usual are left out of the file where the attributes say
/// so, which keeps it short.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    /// The name of a ready look, or one that a person gave it.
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
    /// Every color of the window.
    pub colors: Colors,
    /// Other words for a piece of the window, by its name. Empty takes it away.
    pub words: BTreeMap<String, String>,
}

/// Returns the value itself. serde calls it to leave a switch that is on, as it
/// is made, out of the file. It needs a function that takes a reference.
fn is_on(on: &bool) -> bool {
    *on
}

impl Theme {
    /// Returns on which side of the time a picture stands, or None if it is
    /// only in the menu.
    pub fn beside(&self, corner: Corner) -> Option<Beside> {
        let on = |side: &[Corner]| side.contains(&corner);
        match (on(&self.left_of_time), on(&self.right_of_time)) {
            (true, _) => Some(Beside::Left),
            (_, true) => Some(Beside::Right),
            _ => None,
        }
    }

    /// Returns all pictures that stand beside the time, from left to right.
    pub fn in_the_bar(&self) -> Vec<Corner> {
        [self.left_of_time.clone(), self.right_of_time.clone()].concat()
    }

    /// Moves a picture right before another one in the bar, or right after it with
    /// `after`.
    ///
    /// Returns false and changes nothing if the two are the same, or if `other` is
    /// only in the menu, because then it has no place in the bar.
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

    /// Moves a picture to the end of one side of the time, or with None back
    /// into the menu only.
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
    /// All of them.
    pub const ALL: [Self; 4] = [
        Self::Network,
        Self::Notifications,
        Self::Volume,
        Self::Power,
    ];
}

/// What it takes to undo one change of the look. It is stored as JSON with the
/// change. See [`Theme::way_back`].
///
/// Unknown fields are refused, so that only a text from `way_back` is taken for
/// one of these.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Back {
    /// Each value that changed, by its name, as it was. None when there was
    /// nothing.
    values: BTreeMap<String, Option<toml::Value>>,
    /// Where each picture that moved stood before: true is left of the time,
    /// false right of it, and None only in the menu.
    corners: Vec<(Corner, Option<bool>)>,
    /// All that stood there, from left to right, when only their order changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    order: Vec<Corner>,
}

/// The sides of the time where a picture can stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    Left,
    Right,
}

impl Default for Theme {
    /// Returns the look "Night" at its usual size, which TalkOS starts with.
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

/// The smallest size that a look can have, as a factor.
pub const SMALLEST: f32 = 0.7;
/// The biggest size that a look can have.
pub const BIGGEST: f32 = 2.5;

/// The steps that a browser goes in.
const STEPS: [f32; 10] = [0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5];

/// Returns the next size up or down. A size in between goes to the nearest
/// step on that side. At the end of the steps it stays as it is.
pub fn next_size(size: f32, bigger: bool) -> f32 {
    // Sizes are decimal numbers that are never exact. What is this close to a
    // step counts as that step.
    const SAME: f32 = 0.005;
    let next = match bigger {
        true => STEPS.into_iter().find(|step| *step > size + SAME),
        false => STEPS.into_iter().rev().find(|step| *step < size - SAME),
    };
    next.unwrap_or(size)
}

/// Adds up how far a wheel or two fingers went, until it is enough for one step
/// of the size.
#[derive(Debug, Default)]
pub struct Notches {
    /// What was moved since the last step, below zero for down.
    so_far: f32,
    /// When the last move came.
    last: Option<std::time::Instant>,
}

impl Notches {
    /// Takes one move and returns the steps up, or down below zero.
    ///
    /// A notch of a wheel is one step. Two fingers send many small moves, and
    /// those add up to one now and then, so that the size never jumps. `now` is
    /// the time of the move.
    pub fn turn(&mut self, notches: f32, now: std::time::Instant) -> i32 {
        const PAUSE: std::time::Duration = std::time::Duration::from_millis(400);
        let new = self.last.is_none_or(|last| now - last > PAUSE);
        // A pause or a turn in the other direction starts from nothing. The
        // product is below zero when the two have different signs.
        if new || self.so_far * notches < 0.0 {
            self.so_far = 0.0;
        }
        self.last = Some(now);
        // At most one step at a time, also when a fast wheel reports several
        // notches at once.
        self.so_far += notches.clamp(-1.0, 1.0);
        // Ten times 0.1 is a tiny bit less than 1 for the computer. The 0.01
        // makes sure that it still counts as a whole step.
        let steps = (self.so_far + self.so_far.signum() * 0.01).trunc();
        self.so_far -= steps;
        steps as i32
    }
}

impl Theme {
    // ============================================================================
    // Public API: Reading and Writing the File
    // ============================================================================

    /// Returns the path of the file with the look, in the settings folder.
    pub fn path() -> PathBuf {
        paths::config_dir().join("look.toml")
    }

    /// Returns the look of this user. Without a file it is the usual one.
    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    /// Returns the look from a file, or the usual one if the file can not be
    /// read.
    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path).map_or_else(|_| Self::default(), |text| Self::read(&text))
    }

    /// Returns the look that a text describes. It reads value by value, so that
    /// one mistake costs one value.
    pub fn read(text: &str) -> Self {
        let made = Self::default();
        let Ok(table) = text.parse::<toml::Table>() else {
            return made;
        };
        let word = |key: &str| {
            let value = table.get(key).and_then(toml::Value::as_str).unwrap_or("");
            // A name of a look or a font, and no more than that.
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
        // Start with every usual color, and put the good ones of the file over
        // them. A name that is not a color of the window is left out.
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
        // A switch is only off if the file says so.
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

    /// Returns what a piece of the window says in this look. `usual` is what it
    /// says as it was made, and also what comes back if nobody changed it.
    pub fn word<'a>(&'a self, usual: &'a str) -> &'a str {
        let piece = WORDS.iter().find(|w| w.usual() == usual);
        piece.map_or(usual, |piece| self.says(piece))
    }

    /// Returns the words of one piece: those of this look, or the usual ones.
    pub fn says(&self, piece: &Shown) -> &str {
        let own = self.words.get(piece.id);
        own.map_or_else(|| piece.usual(), String::as_str)
    }

    /// Writes the look to its file. The usual look needs no file, so then the
    /// file is deleted. Returns the error as text.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        if *self == Self::default() {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(paths::config_dir()).map_err(|e| e.to_string())?;
        // Written to a second file first and then renamed. A rename happens in
        // one step, so the look is never half written, whatever happens.
        let new = path.with_extension("new");
        std::fs::write(&new, text).map_err(|e| e.to_string())?;
        std::fs::rename(&new, &path).map_err(|e| e.to_string())
    }

    // ============================================================================
    // Public API: Taking a Change Back
    // ============================================================================

    /// Returns the way back from `after` to this look, as JSON text for
    /// `put_back`.
    ///
    /// It holds only what that change was about, so what was changed later stays.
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
                // Some(true) is left, Some(false) is right, and None is the
                // menu.
                let left = was.map(|side| side == Beside::Left);
                back.corners.push((corner, left));
            }
        }
        if self.in_the_bar() != after.in_the_bar() {
            back.order = self.in_the_bar();
        }
        serde_json::to_string(&back).unwrap_or_default()
    }

    /// Takes a change back from however the look is by now, and saves it.
    ///
    /// `way` is the text from `way_back`. Up to 0.5.11 it was the whole look, and
    /// that still works. Returns the error as text if it can not be saved.
    pub fn put_back(way: &str) -> Result<(), String> {
        Self::load().went_back(way).save()
    }

    /// Returns this look with the change taken back. It saves nothing. A `way`
    /// that is not from `way_back` is read as a whole look, as older versions
    /// wrote it.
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
        // From flat names like "colors/accent" back to a table with parts in
        // it, so that the usual reading checks every value.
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
        // Put them in the order they had. The sort keeps the order of equal
        // ones, so newcomers stay as they were among themselves.
        let place = |c: &Corner| back.order.iter().position(|was| was == c);
        let last = back.order.len();
        look.left_of_time.sort_by_key(|c| place(c).unwrap_or(last));
        look.right_of_time.sort_by_key(|c| place(c).unwrap_or(last));
        look
    }

    /// Returns each value by its name, like "colors/accent". The pictures beside
    /// the time are not in it, because they have a place each.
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

    /// Returns the name of the first thing that will be hard to read, or None if
    /// everything is fine.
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

// ============================================================================
// Public API: Words That Can Be Changed
// ============================================================================

/// A piece of the window whose words a person can change.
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

/// Returns one entry for WORDS. It is `const` so that the list can be made
/// while the program is built.
const fn shown(id: &'static str, words: &'static str, can_go: bool) -> Shown {
    Shown { id, words, can_go }
}

impl Shown {
    /// Returns what it says as it was made, in the language that is spoken now.
    pub fn usual(&self) -> &'static str {
        match self.words {
            "" => self.id,
            words => lang::text(words),
        }
    }

    /// Returns its name for a sentence about it: "The hint in the box says ... now."
    pub fn name(&self) -> &'static str {
        lang::text(&format!("in_the_window.{}.name", self.id))
    }

    /// Returns what people call it, without its words.
    pub fn called(&self) -> &'static [String] {
        lang::list(&format!("in_the_window.{}.called", self.id))
    }

    /// Returns true if a name in the file means this piece. Older files have the
    /// English words in place of the name.
    fn is(&self, name: &str) -> bool {
        self.id == name || !self.words.is_empty() && lang::english(self.words) == name
    }
}

/// Every piece whose words can be changed. The first value is its name in the
/// file, the second its key in the language file, and the last one says whether
/// it can be taken away.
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

/// Keys of words that nobody can change. They say what a switch really does,
/// or where something goes, and stay true under every look, also one from
/// someone else.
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

/// Returns the words of [`TRUE_WORDS`] in the language that is spoken now.
pub fn true_words() -> impl Iterator<Item = &'static str> {
    TRUE_WORDS.iter().map(|key| lang::text(key))
}

/// Returns the words without spaces around them if they are fit for the window:
/// one line of at most 80 characters that shows what it holds. None if not.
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

/// Returns the own words from the file, by the name of the piece. What is
/// unknown, not fit to show, or empty where it may not be, is left out.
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

// ============================================================================
// Public API: The Looks That Come With It
// ============================================================================

/// The looks that come with it, besides "Night". Each has 8 colors in this
/// order: background, panel, line, text, faint, accent, bubble and the text in
/// it.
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

/// Returns the names of all looks, the usual one first.
pub fn names() -> Vec<&'static str> {
    std::iter::once("Night")
        .chain(READY.iter().map(|(name, _)| *name))
        .collect()
}

impl Theme {
    /// Returns the name of the look to change to on a dark or a light computer, or
    /// None if this one can stay.
    ///
    /// Colors that somebody picked themselves stay, and so does a look that is set
    /// not to follow.
    pub fn goes_with(&self, dark: bool) -> Option<&'static str> {
        let is_dark = self.colors.background.light() < 0.5;
        // It is their own when no ready look has this name, or when its
        // background is another one by now.
        let theirs =
            ready(&self.name).is_none_or(|colors| colors.background != self.colors.background);
        let other = if dark { "Night" } else { "Day" };
        (self.follows && !theirs && is_dark != dark).then_some(other)
    }
}

/// Returns the colors of a ready look by its name, or None if there is none.
/// Capital letters make no difference.
pub fn ready(name: &str) -> Option<Colors> {
    if name.eq_ignore_ascii_case("Night") {
        return Some(Colors::default());
    }
    let (_, all) = READY.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))?;
    let [background, panel, line, text, faint, accent, bubble, bubble_text] =
        // Each number holds three bytes, like 0xRR_GGBB. The shift moves the
        // wanted byte to the end, and `as u8` keeps only that one.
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// One change goes back and a later one stays, also with a way back from an
    /// older version.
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

    /// A picture can be put beside another one, and the old order comes back.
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

    /// In every look, also with strong contrast, Paco's bubble differs from the
    /// background and its words and links are easy to read.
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

    /// A bubble that is turned off is still off after writing and reading, and
    /// the change can be taken back.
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

    /// Every ready look has text and small things that can be read.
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

    /// The words of a switch can not be changed by a file, and words that must
    /// be there can not be made empty.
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

    /// A file with mistakes loses only the wrong values, and what is written
    /// can be read again.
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

    /// The size goes to the next step, and stops at both ends.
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

    /// A notch of the wheel is one step, small moves add up, and a pause clears
    /// what is left.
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

// END OF FILE
