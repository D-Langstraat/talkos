//! How the Smart Terminal looks: every color, the fonts and the size.
//!
//! All of it stands in one file that a person can read, change, save and give
//! to someone else. It holds values and nothing that runs. What it leaves out,
//! or gets wrong, is as it was made, so a broken file still gives a window
//! that can be read.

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
            cloud: Rgb(0xf0, 0xb4, 0x5b),
            private: Rgb(0xc3, 0xa1, 0xf5),
            danger: Rgb(0xe5, 0x7a, 0x7a),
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
    pub colors: Colors,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            name: "Night".into(),
            size: 1.0,
            font: String::new(),
            code_font: String::new(),
            colors: Colors::default(),
        }
    }
}

pub const SMALLEST: f32 = 0.7;
pub const BIGGEST: f32 = 2.5;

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
            if fine && all.contains_key(key) {
                all.insert(key.clone(), value.clone());
            }
        }
        let name = word("name");
        Self {
            name: if name.is_empty() { "Mine".into() } else { name },
            size: size
                .filter(|size| size.is_finite())
                .map_or(1.0, |size| size.clamp(SMALLEST, BIGGEST)),
            font: word("font"),
            code_font: word("code_font"),
            colors: all.try_into().unwrap_or(made.colors),
        }
    }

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
        let new = path.with_extension("new");
        std::fs::write(&new, text).map_err(|e| e.to_string())?;
        std::fs::rename(&new, &path).map_err(|e| e.to_string())
    }

    /// What will be hard to read, if anything.
    pub fn hard_to_read(&self) -> Option<&'static str> {
        let c = &self.colors;
        [
            (c.text, c.background, "The text"),
            (c.text, c.panel, "What commands print"),
            (c.bubble_text, c.bubble, "What you say"),
        ]
        .iter()
        .find(|(ink, under, _)| ink.contrast(*under) < 4.5)
        .map(|(_, _, what)| *what)
    }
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
        cloud: warn(usual.cloud),
        private: warn(usual.private),
        danger: warn(usual.danger),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
