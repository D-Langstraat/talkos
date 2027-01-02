// ============================================================================
// File: talkos-overlay/src/drawn.rs
// Module: Drawn (programs on a whole terminal)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Shows programs that draw on a whole terminal, like `htop` and `vim`, right
// in the window: the keys go to them until they end, and then the talk is
// back.
//
//   - How: the program runs in a terminal made by the kernel (a "pty"). It has
//     two ends. The program has one, and what it writes there is read at the
//     other end, here.
//   - What it writes is letters mixed with orders like "go to line 3". The
//     alacritty_terminal crate keeps the page that comes of it, and this file
//     draws that page and turns keys into what a terminal sends.
//   - Whether a command may run is not decided here, but before that.
// ============================================================================

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use alacritty_terminal::event::{Event as Told, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color as Paint, CursorShape, NamedColor, Processor};
use iced::futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use iced::keyboard::{key::Named, Key, Modifiers};
use iced::widget::canvas::{self, Canvas, Frame, Text};
use iced::{mouse, Color, Element, Event, Fill, Font, Point, Rectangle, Renderer, Size, Theme};
use talkos_core::core::assistant::reply::OnScreen;
use talkos_core::core::exec::journal::Record;
use talkos_core::core::exec::runner::Outcome;
use talkos_core::core::exec::their_shell;

use crate::look;

// ============================================================================
// Public API: A Program That Draws
// ============================================================================

/// Letters are this much bigger than the small ones of the window.
const BIGGER: f32 = 1.08;
/// How high a line is, in sizes of its letters.
const LINE_HEIGHT: f32 = 1.3;

/// What comes from there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    /// There is something new to show.
    Drew,
    /// With its number, when it had one.
    Ended(Option<i32>),
}

/// The size of the terminal, counted in letters and not in dots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cells {
    wide: usize,
    high: usize,
}

impl Dimensions for Cells {
    /// No lines are kept above the screen, so all of them are the ones in
    /// sight.
    fn total_lines(&self) -> usize {
        self.high
    }
    /// How many lines are in sight.
    fn screen_lines(&self) -> usize {
        self.high
    }
    /// How many letters go into a line.
    fn columns(&self) -> usize {
        self.wide
    }
}

/// Writes back what the terminal answers when a program asks it something, for
/// example where the cursor is.
#[derive(Clone)]
struct Answers(Arc<Mutex<File>>);

impl EventListener for Answers {
    /// Called for all that happens in the terminal. Only an answer to the
    /// program matters here.
    fn send_event(&self, told: Told) {
        if let Told::PtyWrite(text) = told {
            let _ = lock(&self.0).write_all(text.as_bytes());
        }
    }
}

/// Returns what is behind the lock, also after another thread broke off while
/// it had it.
fn lock<T>(one: &Mutex<T>) -> MutexGuard<'_, T> {
    one.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A program that is running in the window, or has just ended. `term` is the
/// page it draws on, and `ours` is our end of its terminal.
pub struct Drawn {
    pub name: String,
    ran: OnScreen,
    began: Instant,
    term: Arc<Mutex<Term<Answers>>>,
    ours: Arc<Mutex<File>>,
    child: Arc<Mutex<Child>>,
    /// Goes up with everything that was drawn.
    round: Arc<AtomicU32>,
    /// It ended, and what it said last stays until a key.
    pub ended: Option<Option<i32>>,
}

/// Makes a new terminal of this size and returns both ends, ours first.
fn a_terminal(cells: Cells) -> std::io::Result<(File, OwnedFd)> {
    let size = size_of(cells);
    let (mut ours, mut theirs) = (-1, -1);
    // SAFETY: openpty fills in both descriptors on success, and each is owned
    // right after.
    unsafe {
        if libc::openpty(
            &mut ours,
            &mut theirs,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &size,
        ) != 0
        {
            return Err(std::io::Error::last_os_error());
        }
        let ends = (File::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs));
        // CLOEXEC closes them in every program that is started, so that none
        // of them gets an end by accident. The one it should have is given to
        // it below.
        for end in [ours, theirs] {
            libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        Ok(ends)
    }
}

/// The same size in the form that the kernel wants.
fn size_of(cells: Cells) -> libc::winsize {
    let short = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    libc::winsize {
        ws_row: short(cells.high),
        ws_col: short(cells.wide),
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

impl Drawn {
    /// Starts it. The line was checked where it was understood.
    ///
    /// Returns the program, and the channel that brings its news.
    pub fn start(what: &OnScreen) -> std::io::Result<(Self, UnboundedReceiver<News>)> {
        let cells = Cells { wide: 80, high: 24 };
        let (ours, theirs) = a_terminal(cells)?;
        let mut bash = Command::new("bash");
        bash.args(["-c", &what.line])
            .current_dir(&what.folder)
            .env("PATH", their_shell::path())
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .stdin(theirs.try_clone()?)
            .stdout(theirs.try_clone()?)
            .stderr(theirs);
        // SAFETY: only system calls that are allowed between fork and exec.
        unsafe {
            // The program gets a session of its own, with this terminal as the
            // one it belongs to. Without that, Ctrl+C would not reach it.
            bash.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = Arc::new(Mutex::new(bash.spawn()?));
        // `bash` still holds the program's end of the terminal. As long as
        // somebody here has that open, the reading would never come to an end.
        drop(bash);
        let reads = ours.try_clone()?;
        let ours = Arc::new(Mutex::new(ours));
        let config = Config {
            scrolling_history: 0,
            ..Config::default()
        };
        let term = Term::new(config, &cells, Answers(Arc::clone(&ours)));
        let drawn = Self {
            name: what.name.clone(),
            ran: what.clone(),
            began: Instant::now(),
            term: Arc::new(Mutex::new(term)),
            ours,
            child,
            round: Arc::default(),
            ended: None,
        };
        let (tells, told) = unbounded();
        drawn.listen(reads, tells);
        Ok((drawn, told))
    }

    /// Starts the thread that reads what the program writes, and sends news
    /// about it until the program has ended.
    fn listen(&self, mut reads: File, tells: UnboundedSender<News>) {
        let (term, round) = (Arc::clone(&self.term), Arc::clone(&self.round));
        let child = Arc::clone(&self.child);
        // Many small pieces are one picture. So the first piece starts a short
        // wait, and those that come in the meantime need no news of their own.
        let waits = Arc::new(AtomicBool::new(false));
        let shows = Arc::clone(&waits);
        let pictures = tells.clone();
        std::thread::spawn(move || {
            let mut reader: Processor = Processor::new();
            let mut buffer = [0u8; 16 * 1024];
            // `n @ 1..` means at least one byte. Zero bytes or an error is the
            // end.
            while let Ok(n @ 1..) = reads.read(&mut buffer) {
                reader.advance(&mut *lock(&term), &buffer[..n]);
                round.fetch_add(1, Ordering::Relaxed);
                if !shows.swap(true, Ordering::Relaxed) {
                    let (shows, pictures) = (Arc::clone(&shows), pictures.clone());
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(16));
                        shows.store(false, Ordering::Relaxed);
                        let _ = pictures.unbounded_send(News::Drew);
                    });
                }
            }
            let code = lock(&child).wait().ok().and_then(|status| status.code());
            let _ = tells.unbounded_send(News::Ended(code));
        });
        drop(waits);
    }

    /// Returns it as an entry for the list of commands. None of what it drew
    /// goes there. `code` is the number it ended with.
    pub fn as_a_command(&self, code: Option<i32>) -> Record {
        let done = Outcome {
            exit_code: code,
            duration_ms: u64::try_from(self.began.elapsed().as_millis()).unwrap_or(u64::MAX),
            ..Outcome::default()
        };
        Record {
            by_hand: self.ran.typed.clone(),
            ..Record::new(&self.ran.line, &self.ran.folder, &done)
        }
    }

    /// Sends bytes to the program as if they were typed.
    pub fn types(&self, bytes: &[u8]) {
        let _ = lock(&self.ours).write_all(bytes);
    }

    /// Text from the clipboard, marked as such for a program that wants to
    /// know. The end mark can't be in it, or the rest would count as typed.
    pub fn pastes(&self, text: &str) {
        let text = text
            .replace("\r\n", "\r")
            .replace('\n', "\r")
            .replace('\u{1b}', "");
        let marked = lock(&self.term).mode().contains(TermMode::BRACKETED_PASTE);
        match marked {
            true => self.types(["\u{1b}[200~", &text, "\u{1b}[201~"].concat().as_bytes()),
            false => self.types(text.as_bytes()),
        }
    }

    /// Gives the terminal this many letters and lines, and tells the program.
    pub fn fits(&self, wide: usize, high: usize) {
        let cells = Cells { wide, high };
        let mut term = lock(&self.term);
        if term.columns() == wide && term.screen_lines() == high {
            return;
        }
        term.resize(cells);
        // Let go at once: the reading thread needs it, and the program draws
        // anew after the call below.
        drop(term);
        self.round.fetch_add(1, Ordering::Relaxed);
        let size = size_of(cells);
        // SAFETY: plain system call with a struct on this stack.
        unsafe { libc::ioctl(lock(&self.ours).as_raw_fd(), libc::TIOCSWINSZ, &size) };
    }

    /// Returns the bytes that this key is in a terminal, or None if it is
    /// nothing there. `text` is what the key would write, and `held` are Shift
    /// and the like.
    pub fn key(&self, key: &Key, text: Option<&str>, held: Modifiers) -> Option<Vec<u8>> {
        let own_arrows = lock(&self.term).mode().contains(TermMode::APP_CURSOR);
        bytes_of(key, text, held, own_arrows)
    }

    /// Moves through a page with the wheel. A program that asked for the mouse
    /// gets the wheel itself, and any other one gets an arrow key three times.
    pub fn scrolls(&self, up: bool) {
        let mode = *lock(&self.term).mode();
        let lines = match mode {
            m if m.intersects(TermMode::MOUSE_MODE) && m.contains(TermMode::SGR_MOUSE) => {
                let button = if up { 64 } else { 65 };
                return self.types(format!("\u{1b}[<{button};1;1M").as_bytes());
            }
            m if m.contains(TermMode::APP_CURSOR) => ["\u{1b}OA", "\u{1b}OB"],
            _ => ["\u{1b}[A", "\u{1b}[B"],
        };
        self.types(lines[usize::from(!up)].repeat(3).as_bytes());
    }

    /// Returns the words on the page, for whoever hears them.
    pub fn words(&self) -> String {
        let term = lock(&self.term);
        let grid = term.grid();
        let mut all = String::new();
        let mut line = None;
        for one in grid.display_iter() {
            if line
                .replace(one.point.line)
                .is_some_and(|l| l != one.point.line)
            {
                all.truncate(all.trim_end_matches(' ').len());
                all.push('\n');
            }
            all.push(one.c);
        }
        all.trim_end().to_string()
    }

    /// Shows the page. `fits` makes the message for when another number of
    /// letters and lines has room.
    pub fn view<'a, Message: 'a>(
        &'a self,
        fits: fn(usize, usize) -> Message,
    ) -> Element<'a, Message> {
        Canvas::new(Sheet { drawn: self, fits })
            .width(Fill)
            .height(Fill)
            .into()
    }
}

impl Drop for Drawn {
    /// Tells the program to end when the page goes away and it is still
    /// running.
    fn drop(&mut self) {
        // What a terminal does when its window closes.
        if self.ended.is_none() {
            let group = lock(&self.child).id() as i32;
            // SAFETY: plain system call on a group that begins with a child
            // that hasn't been waited for.
            unsafe { libc::kill(-group, libc::SIGHUP) };
        }
    }
}

// ============================================================================
// Internal Helpers: Keys
// ============================================================================

/// Turns a key into the bytes that a terminal sends for it. `own_arrows` is a
/// mode that a program can ask for, in which the arrows are written another
/// way.
fn bytes_of(key: &Key, text: Option<&str>, held: Modifiers, own_arrows: bool) -> Option<Vec<u8>> {
    // This is how terminals count the keys that are held: 1 for none, and 1, 2
    // and 4 more for Shift, Alt and Ctrl.
    let with = 1 + u8::from(held.shift()) + 2 * u8::from(held.alt()) + 4 * u8::from(held.control());
    let letter = |last: char| match with {
        1 if own_arrows => format!("\u{1b}O{last}"),
        1 => format!("\u{1b}[{last}"),
        _ => format!("\u{1b}[1;{with}{last}"),
    };
    let number = |n: u8| match with {
        1 => format!("\u{1b}[{n}~"),
        _ => format!("\u{1b}[{n};{with}~"),
    };
    let first = |last: char| match with {
        1 => format!("\u{1b}O{last}"),
        _ => format!("\u{1b}[1;{with}{last}"),
    };
    let alt = |bytes: Vec<u8>| match held.alt() {
        true => [vec![0x1b], bytes].concat(),
        false => bytes,
    };
    let said = match key {
        Key::Named(named) => match named {
            Named::Enter => return Some(alt(vec![b'\r'])),
            Named::Backspace => return Some(alt(vec![if held.control() { 8 } else { 0x7f }])),
            Named::Escape => return Some(alt(vec![0x1b])),
            Named::Space if held.control() => return Some(alt(vec![0])),
            Named::Space => return Some(alt(vec![b' '])),
            Named::Tab if held.shift() => "\u{1b}[Z".into(),
            Named::Tab => return Some(alt(vec![b'\t'])),
            Named::ArrowUp => letter('A'),
            Named::ArrowDown => letter('B'),
            Named::ArrowRight => letter('C'),
            Named::ArrowLeft => letter('D'),
            Named::End => letter('F'),
            Named::Home => letter('H'),
            Named::Insert => number(2),
            Named::Delete => number(3),
            Named::PageUp => number(5),
            Named::PageDown => number(6),
            Named::F1 => first('P'),
            Named::F2 => first('Q'),
            Named::F3 => first('R'),
            Named::F4 => first('S'),
            Named::F5 => number(15),
            Named::F6 => number(17),
            Named::F7 => number(18),
            Named::F8 => number(19),
            Named::F9 => number(20),
            Named::F10 => number(21),
            Named::F11 => number(23),
            Named::F12 => number(24),
            _ => return None,
        },
        Key::Character(c) if held.control() => {
            let c = c.chars().next()?.to_ascii_lowercase();
            let byte = match c {
                // Ctrl and a letter is the place of the letter in the
                // alphabet: Ctrl+C is 3.
                'a'..='z' => c as u8 - b'a' + 1,
                '[' => 0x1b,
                '\\' => 0x1c,
                ']' => 0x1d,
                '^' | '6' => 0x1e,
                '_' | '-' | '/' => 0x1f,
                '@' | '2' => 0,
                _ => return None,
            };
            return Some(alt(vec![byte]));
        }
        _ => return text.map(|text| alt(text.as_bytes().to_vec())),
    };
    Some(said.into_bytes())
}

// ============================================================================
// Internal Helpers: Drawing the Page
// ============================================================================

/// The page as something that the toolkit can draw.
struct Sheet<'a, Message> {
    drawn: &'a Drawn,
    fits: fn(usize, usize) -> Message,
}

/// What is kept from one picture to the next: the finished drawing, and for
/// which round and which size of letters it was made.
#[derive(Default)]
struct Kept {
    cache: canvas::Cache,
    of: std::cell::Cell<(u32, u32)>,
}

/// The size of the letters.
fn letters() -> f32 {
    (look::size() * BIGGER).max(8.0)
}

/// Returns how wide and how high one letter is. All of them are the same.
///
/// It is measured, and kept until the size or the font changes. Many letters
/// at once are measured, so that the part of a dot in each is not lost.
fn cell() -> Size {
    use iced::advanced::text::{self, Paragraph};
    static LAST: Mutex<Option<(f32, Font, Size)>> = Mutex::new(None);
    let (size, font) = (letters(), look::code());
    let mut last = lock(&LAST);
    if let Some((_, _, cell)) = last.filter(|(s, f, _)| *s == size && *f == font) {
        return cell;
    }
    const MANY: usize = 50;
    let line = "M".repeat(MANY);
    let wide = iced::advanced::graphics::text::Paragraph::with_text(text::Text {
        content: line.as_str(),
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: text::LineHeight::Relative(LINE_HEIGHT),
        font,
        align_x: text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: text::Shaping::Basic,
        wrapping: text::Wrapping::None,
    })
    .min_width()
        / MANY as f32;
    let cell = Size::new(wide.max(1.0), (size * LINE_HEIGHT).round().max(1.0));
    *last = Some((size, font, cell));
    cell
}

impl<Message> canvas::Program<Message> for Sheet<'_, Message> {
    type State = Kept;

    /// Sends a message if the page and the room for it do not have the same
    /// size any more. There are limits, because a program can not do much with
    /// a tiny page.
    fn update(
        &self,
        _: &mut Kept,
        _: &Event,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let cell = cell();
        let wide = ((bounds.width / cell.width) as usize).clamp(20, 500);
        let high = ((bounds.height / cell.height) as usize).clamp(4, 300);
        let same = {
            let term = lock(&self.drawn.term);
            term.columns() == wide && term.screen_lines() == high
        };
        (!same).then(|| canvas::Action::publish((self.fits)(wide, high)))
    }

    /// Draws the page, and does it anew only when something was drawn since or
    /// the letters have another size.
    fn draw(
        &self,
        kept: &Kept,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let now = (
            self.drawn.round.load(Ordering::Relaxed),
            letters().to_bits(),
        );
        if kept.of.replace(now) != now {
            kept.cache.clear();
        }
        let sheet = kept.cache.draw(renderer, bounds.size(), |frame| {
            paint(frame, &lock(&self.drawn.term));
        });
        vec![sheet]
    }
}

/// Letters of one kind that stand side by side.
struct Run {
    from: usize,
    wide: usize,
    text: String,
    ink: Color,
    paper: Option<Color>,
    flags: Flags,
}

/// Draws the whole page. Letters of the same kind that stand side by side are
/// drawn as one text, which is much quicker than each alone.
fn paint(frame: &mut Frame, term: &Term<Answers>) {
    let cell = cell();
    let content = term.renderable_content();
    let place = content.cursor.point;
    let shape = content.cursor.shape;
    let mut line = None;
    let mut runs: Vec<Run> = Vec::new();
    let colors = content.colors;
    let color = |paint: Paint, bright: bool| match paint {
        Paint::Spec(rgb) => Some(Color::from_rgb8(rgb.r, rgb.g, rgb.b)),
        Paint::Indexed(n) => colors[usize::from(n)]
            .map(|rgb| Color::from_rgb8(rgb.r, rgb.g, rgb.b))
            .or_else(|| Some(of_the_table(n))),
        Paint::Named(name) => named(name, bright),
    };
    for one in content.display_iter {
        let before = line.replace(one.point.line);
        if let Some(before) = before.filter(|before| *before != one.point.line) {
            put(frame, &runs, before.0, cell);
            runs.clear();
        }
        let flags = one.flags;
        // A wide letter, like a Chinese one, takes two places. The second one
        // is empty and is not drawn.
        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let mut ink = color(one.fg, flags.contains(Flags::BOLD)).unwrap_or_else(look::ink);
        let mut paper = color(one.bg, false);
        if matches!(one.bg, Paint::Named(NamedColor::Background)) {
            paper = None;
        }
        if flags.contains(Flags::DIM) {
            ink.a = 0.6;
        }
        let on_it = one.point == place && shape == CursorShape::Block;
        // Letters and paper change their colors with each other. The place of
        // the cursor has colors of its own, which are set right after this.
        if flags.contains(Flags::INVERSE) != on_it {
            let under = paper.unwrap_or_else(look::inset);
            paper = Some(ink);
            ink = under;
        }
        if on_it {
            paper = Some(look::accent());
            ink = look::on_accent();
        }
        let c = match flags.contains(Flags::HIDDEN) {
            true => ' ',
            false => one.c,
        };
        let wide = if flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        let kind = flags & (Flags::BOLD | Flags::ITALIC | Flags::ALL_UNDERLINES | Flags::STRIKEOUT);
        let at = one.point.column.0;
        // Only plain letters are sure to be as wide as they should be.
        let plain = wide == 1 && c.is_ascii();
        match runs.last_mut() {
            Some(run)
                if plain
                    && run.text.is_ascii()
                    && run.from + run.wide == at
                    && (run.ink, run.paper, run.flags) == (ink, paper, kind) =>
            {
                run.text.push(c);
                run.wide += 1;
            }
            _ => runs.push(Run {
                from: at,
                wide,
                text: c.to_string(),
                ink,
                paper,
                flags: kind,
            }),
        }
    }
    if let Some(last) = line {
        put(frame, &runs, last.0, cell);
    }
    let thin = match shape {
        CursorShape::Beam => Some(Size::new(2.0, cell.height)),
        CursorShape::Underline => Some(Size::new(cell.width, 2.0)),
        _ => None,
    };
    if let Some(size) = thin {
        let at = Point::new(
            place.column.0 as f32 * cell.width,
            (place.line.0 + 1) as f32 * cell.height - size.height,
        );
        frame.fill_rectangle(at, size, look::accent());
    }
}

/// Draws the letters of one line. `line` is its number from the top.
fn put(frame: &mut Frame, runs: &[Run], line: i32, cell: Size) {
    let top = line as f32 * cell.height;
    for run in runs {
        let at = Point::new(run.from as f32 * cell.width, top);
        let size = Size::new(run.wide as f32 * cell.width, cell.height);
        if let Some(paper) = run.paper {
            // A hair more, so that no line shows between two of them.
            let size = Size::new(size.width + 0.5, size.height + 0.5);
            frame.fill_rectangle(at, size, paper);
        }
        if run.flags.intersects(Flags::ALL_UNDERLINES) {
            let below = Point::new(at.x, top + cell.height - 2.0);
            frame.fill_rectangle(below, Size::new(size.width, 1.0), run.ink);
        }
        if run.flags.contains(Flags::STRIKEOUT) {
            let through = Point::new(at.x, top + cell.height / 2.0);
            frame.fill_rectangle(through, Size::new(size.width, 1.0), run.ink);
        }
        if run.text.trim().is_empty() {
            continue;
        }
        let mut font = look::code();
        if run.flags.contains(Flags::BOLD) {
            font.weight = iced::font::Weight::Bold;
        }
        if run.flags.contains(Flags::ITALIC) {
            font.style = iced::font::Style::Italic;
        }
        frame.fill_text(Text {
            content: run.text.clone(),
            position: at,
            color: run.ink,
            size: letters().into(),
            line_height: iced::widget::text::LineHeight::Relative(LINE_HEIGHT),
            font,
            shaping: match run.text.is_ascii() {
                true => iced::widget::text::Shaping::Basic,
                false => iced::widget::text::Shaping::Advanced,
            },
            ..Text::default()
        });
    }
}

/// The eight colors and their bright ones, which can be read on dark and on
/// light paper.
///
/// This one is for dark paper. Each number is red, green and blue.
const DARK: [u32; 16] = [
    0x3b4252, 0xe06c75, 0x7ec699, 0xe5c07b, 0x6cb2f7, 0xc58fe6, 0x5fcfc4, 0xc8cdd8, 0x6b7489,
    0xf08a92, 0x9be0b3, 0xf2d594, 0x8fc6ff, 0xd8abf2, 0x86e3da, 0xf2f4f8,
];
/// The same sixteen for light paper.
const LIGHT: [u32; 16] = [
    0x2b303b, 0xb3261e, 0x1f7a3d, 0x8a5a00, 0x1a5fb4, 0x7b3fa0, 0x0b7285, 0x6b7280, 0x5c6370,
    0xc9372c, 0x2a9d4f, 0xa66d00, 0x2f7ad1, 0x9355bb, 0x128a9e, 0x3b4252,
];

/// Whether the paper of the window is dark.
fn is_dark() -> bool {
    let paper = look::paper();
    paper.r + paper.g + paper.b < 1.5
}

/// One of the sixteen colors, the one for this paper.
fn one_of_sixteen(n: u8) -> Color {
    let table = if is_dark() { &DARK } else { &LIGHT };
    let [_, r, g, b] = table[usize::from(n)].to_be_bytes();
    Color::from_rgb8(r, g, b)
}

/// One of the 256 colors that a terminal has.
fn of_the_table(n: u8) -> Color {
    match n {
        0..=15 => one_of_sixteen(n),
        // These are a cube with six steps each of red, green and blue.
        16..=231 => {
            let n = n - 16;
            let step = |n: u8| if n == 0 { 0 } else { 55 + 40 * n };
            Color::from_rgb8(step(n / 36), step(n / 6 % 6), step(n % 6))
        }
        // The last 24 are greys from dark to light.
        _ => {
            let grey = 8 + 10 * (n - 232);
            Color::from_rgb8(grey, grey, grey)
        }
    }
}

/// The color with this name, or None for the paper itself. `bright` picks the
/// brighter one of the first eight, which is what terminals do with bold
/// letters.
fn named(name: NamedColor, bright: bool) -> Option<Color> {
    let n = name as usize;
    match name {
        NamedColor::Background => None,
        NamedColor::Cursor => Some(look::accent()),
        _ if n < 8 => Some(one_of_sixteen(n as u8 + if bright { 8 } else { 0 })),
        _ if n < 16 => Some(one_of_sixteen(n as u8)),
        NamedColor::DimForeground => Some(look::faint()),
        _ => Some(look::ink()),
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Starts this line of Bash and returns the program and its news.
    fn a_program(line: &str) -> (Drawn, UnboundedReceiver<News>) {
        let what = OnScreen {
            name: "it".into(),
            line: line.into(),
            typed: None,
            folder: "/tmp".into(),
        };
        Drawn::start(&what).unwrap()
    }

    /// Waits until the page says this, at most ten seconds, and returns its
    /// words.
    fn until(drawn: &Drawn, says: &str) -> String {
        let since = Instant::now();
        loop {
            let words = drawn.words();
            if words.contains(says) {
                return words;
            }
            assert!(since.elapsed() < Duration::from_secs(10), "{words}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// What it writes stands where it wanted it, it gets the key, and the news
    /// tells the number it ended with.
    #[test]
    fn a_program_draws_where_it_wants_and_hears_the_keys() {
        let (drawn, mut told) = a_program(
            "printf '\\033[2J\\033[3;5Hhere'; read -rsn1 key; printf ' it was %s' \"$key\"; exit 3",
        );
        let words = until(&drawn, "here");
        assert_eq!(words.lines().nth(2), Some("    here"));
        drawn.types(b"q");
        until(&drawn, "it was q");
        let since = Instant::now();
        loop {
            if let Ok(News::Ended(code)) = told.try_recv() {
                assert_eq!(code, Some(3));
                break;
            }
            assert!(since.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The program is told when the size changes.
    #[test]
    fn it_knows_how_big_it_is() {
        let (drawn, _told) =
            a_program("trap 'stty size' WINCH; stty size; while :; do sleep 0.05; done");
        until(&drawn, "24 80");
        drawn.fits(100, 30);
        until(&drawn, "30 100");
    }

    /// Each key becomes the bytes that a terminal sends for it.
    #[test]
    fn keys_are_what_a_terminal_makes_of_them() {
        let none = Modifiers::empty();
        let letter = |c: &str| Key::Character(c.into());
        for (key, text, held, own, bytes) in [
            (letter("a"), Some("a"), none, false, &b"a"[..]),
            (letter("c"), None, Modifiers::CTRL, false, b"\x03"),
            (letter("x"), Some("x"), Modifiers::ALT, false, b"\x1bx"),
            (Key::Named(Named::Escape), None, none, false, b"\x1b"),
            (Key::Named(Named::ArrowUp), None, none, false, b"\x1b[A"),
            (Key::Named(Named::ArrowUp), None, none, true, b"\x1bOA"),
            (
                Key::Named(Named::ArrowLeft),
                None,
                Modifiers::CTRL,
                true,
                b"\x1b[1;5D",
            ),
            (
                Key::Named(Named::Tab),
                None,
                Modifiers::SHIFT,
                false,
                b"\x1b[Z",
            ),
            (Key::Named(Named::PageDown), None, none, false, b"\x1b[6~"),
            (Key::Named(Named::F5), None, none, false, b"\x1b[15~"),
        ] {
            let said = bytes_of(&key, text, held, own);
            assert_eq!(said.as_deref(), Some(bytes), "{key:?}");
        }
    }

    /// A mark for the end inside of a paste loses what makes it one, so all of
    /// the text still counts as pasted.
    #[test]
    fn a_paste_cant_end_itself() {
        let (drawn, _told) = a_program("printf '\\033[?2004h'; echo ready; cat -v");
        until(&drawn, "ready");
        drawn.pastes("rm x\u{1b}[201~\nmore");
        // The terminal shows what is typed, and the marks stand around all.
        let words = until(&drawn, "201~");
        let from = words.find("200~").unwrap();
        assert!(words[from..].contains("rm x[201~"), "{words}");
        assert_eq!(words.matches("\u{1b}").count(), 0);
    }
}

// END OF FILE
