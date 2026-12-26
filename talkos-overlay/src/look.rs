//! Every color, font and size in the window comes from here, and here it
//! comes from the person's own look (see `talkos_core::core::theme`).

use std::sync::RwLock;
use std::time::SystemTime;

use iced::{Color, Font};

use talkos_core::core::lang;
use talkos_core::core::settings::Settings;
use talkos_core::core::theme::{Clock, Corner, Rgb, Theme};

struct Now {
    look: Option<Theme>,
    /// When the file changed that this was read from.
    from: Option<SystemTime>,
    font: Font,
    code: Font,
}

static NOW: RwLock<Now> = RwLock::new(Now {
    look: None,
    from: None,
    font: Font::DEFAULT,
    code: Font::MONOSPACE,
});

/// Speak the language that is chosen now. This only reads the settings when
/// their file changed.
pub fn read_language() {
    static FROM: RwLock<Option<Option<SystemTime>>> = RwLock::new(None);
    let from = std::fs::metadata(Settings::path())
        .and_then(|about| about.modified())
        .ok();
    let mut last = FROM.write().unwrap_or_else(|e| e.into_inner());
    if *last != Some(from) {
        *last = Some(from);
        lang::follow(&Settings::load().unwrap_or_default().language);
    }
}

/// Read it again when its file changed. Returns whether it did.
pub fn read() -> bool {
    read_language();
    let from = std::fs::metadata(Theme::path())
        .and_then(|about| about.modified())
        .ok();
    let mut now = NOW.write().unwrap_or_else(|e| e.into_inner());
    if now.look.is_some() && now.from == from {
        return false;
    }
    let look = Theme::load();
    let named = |name: &str, usual: Font| match name {
        "" => usual,
        // Fonts are named for as long as the program runs, and there are few.
        name => Font::with_name(Box::leak(name.to_string().into_boxed_str())),
    };
    now.font = named(&look.font, Font::DEFAULT);
    now.code = named(&look.code_font, Font::MONOSPACE);
    now.look = Some(look);
    now.from = from;
    true
}

/// The words in the window, in the font of the look.
pub fn text<'a>(words: impl iced::widget::text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    iced::widget::text(words).font(font())
}

/// What a piece of the window says, in the words of the person when they chose
/// others.
pub fn word(usual: &str) -> String {
    with(|look| look.word(usual).to_string())
}

/// As it was made, for when nothing can be read any more.
pub fn as_made() {
    if let Err(e) = Theme::default().save() {
        eprintln!("the look stays: {e}");
    }
    NOW.write().unwrap_or_else(|e| e.into_inner()).look = None;
    read();
}

/// Another size of the letters, seen at once and kept.
pub fn resize(size: f32) {
    let mut look = with(Clone::clone);
    look.size = size;
    if let Err(e) = look.save() {
        eprintln!("the size isn't kept: {e}");
    }
    let mut now = NOW.write().unwrap_or_else(|e| e.into_inner());
    now.look = Some(look);
}

/// Whether it takes good eyes to read what the look makes of it.
pub fn is_hard_to_read() -> bool {
    with(|look| look.hard_to_read().is_some())
}

fn with<T>(get: impl Fn(&Theme) -> T) -> T {
    let now = NOW.read().unwrap_or_else(|e| e.into_inner());
    match &now.look {
        Some(look) => get(look),
        None => get(&Theme::default()),
    }
}

fn color(get: impl Fn(&Theme) -> Rgb) -> Color {
    let Rgb(red, green, blue) = with(get);
    Color::from_rgb8(red, green, blue)
}

pub fn paper() -> Color {
    color(|look| look.colors.background)
}

pub fn inset() -> Color {
    color(|look| look.colors.panel)
}

/// What someone types in: a bit lighter than the page. White paper has no
/// lighter, and there the edge does it.
pub fn field() -> Color {
    color(|look| {
        let paper = look.colors.background;
        let white = Rgb(255, 255, 255);
        match paper.contrast(white) < 4.5 {
            true => paper.mix(white, 0.8),
            false => paper.mix(look.colors.text, 0.09),
        }
    })
}

/// Its edge, while the keys go somewhere else.
pub fn field_edge() -> Color {
    color(|look| look.colors.background.mix(look.colors.text, 0.28))
}

pub fn line() -> Color {
    color(|look| look.colors.line)
}

pub fn ink() -> Color {
    color(|look| look.colors.text)
}

pub fn faint() -> Color {
    color(|look| look.colors.faint)
}

pub fn accent() -> Color {
    color(|look| look.colors.accent)
}

/// The main button while the mouse is on it.
pub fn accent_lit() -> Color {
    color(|look| look.colors.accent.mix(look.colors.text, 0.2))
}

/// On top of the accent.
pub fn on_accent() -> Color {
    color(|look| {
        let c = &look.colors;
        [c.panel, c.background, c.text]
            .into_iter()
            .max_by(|a, b| a.contrast(c.accent).total_cmp(&b.contrast(c.accent)))
            .unwrap_or(c.panel)
    })
}

pub fn bubble() -> Color {
    color(|look| look.colors.bubble)
}

pub fn bubble_ink() -> Color {
    color(|look| look.colors.bubble_text)
}

pub fn cloud() -> Color {
    color(|look| look.colors.cloud)
}

/// The time in the bar.
pub fn clock() -> Color {
    color(|look| match look.clock {
        Clock::Color(own) => own,
        Clock::Usual | Clock::Gone => look.colors.text,
    })
}

/// The same on what is lit: the nearest to it that can be read there.
pub fn clock_when_lit() -> Color {
    color(|look| {
        let own = match look.clock {
            Clock::Color(own) => own,
            Clock::Usual | Clock::Gone => look.colors.text,
        };
        let nearer = |share: u8| own.mix(look.colors.text, f64::from(share) / 10.0);
        let reads = |c: &Rgb| c.contrast(look.colors.line) >= 4.5;
        (0..=10).map(nearer).find(reads).unwrap_or(look.colors.text)
    })
}

/// Which pictures stand on which side of the time.
pub fn beside_the_time() -> (Vec<Corner>, Vec<Corner>) {
    with(|look| (look.left_of_time.clone(), look.right_of_time.clone()))
}

pub fn is_clock_gone() -> bool {
    with(|look| look.clock == Clock::Gone)
}

pub fn private() -> Color {
    color(|look| look.colors.private)
}

pub fn danger() -> Color {
    color(|look| look.colors.danger)
}

pub fn size() -> f32 {
    with(|look| look.size)
}

pub fn font() -> Font {
    NOW.read().unwrap_or_else(|e| e.into_inner()).font
}

/// For commands and what they print.
pub fn code() -> Font {
    NOW.read().unwrap_or_else(|e| e.into_inner()).code
}
