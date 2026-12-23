//! The TalkOS window.
//!
//! One line to type in, one answer below it, and nothing else. Pressing the
//! quick key again, or Escape, puts it away. The conversation lives in the
//! service, so closing the window loses nothing.

mod toggle;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::futures::channel::mpsc;
use iced::keyboard::{self, key};
use iced::widget::{
    button, column, container, mouse_area, operation, row, scrollable, space, stack, text,
    text_input, Column,
};
use iced::{
    border, event, mouse, window, Background, Color, Element, Event, Fill, Font, Length, Padding,
    Shadow, Size, Subscription, Task, Theme,
};

use talkos_core::core::assistant::brain::Source;
use talkos_core::core::assistant::chats::ChatLine;
use talkos_core::core::assistant::get_model::Going;
use talkos_core::core::assistant::matches::{Match, Matches};
use talkos_core::core::assistant::{Progress, Reply, Status};
use talkos_core::core::keys::{self, Secret};
use talkos_core::core::paths;
use talkos_core::core::settings::AiMode;
use talkos_service::client::{Client, Welcome};

/// How big it is the first time. After that it is as big as it was left.
const FIRST: Size = Size::new(880.0, 680.0);
const LEAST: Size = Size::new(480.0, 320.0);
/// How close to the edge a press resizes the window.
const EDGE: f32 = 6.0;
const INPUT: &str = "say";
const TALK: &str = "talk";
/// Older exchanges than this many stay in the chat, not in the window.
const SHOWN: usize = 60;

const PAPER: Color = Color::from_rgb8(0x16, 0x1a, 0x21);
const INSET: Color = Color::from_rgb8(0x0e, 0x11, 0x16);
const LINE: Color = Color::from_rgb8(0x2c, 0x33, 0x3f);
const INK: Color = Color::from_rgb8(0xec, 0xef, 0xf4);
const FAINT: Color = Color::from_rgb8(0x93, 0x9d, 0xad);
const ACCENT: Color = Color::from_rgb8(0x5e, 0xc8, 0xb4);
const CLOUD: Color = Color::from_rgb8(0xf0, 0xb4, 0x5b);

fn main() -> iced::Result {
    // A second press of the quick key closes the window that is open.
    let Some(presses) = toggle::first_or_close() else {
        return Ok(());
    };
    let presses = Arc::new(Mutex::new(Some(presses)));
    iced::application(
        move || App::new(Arc::clone(&presses)),
        App::update,
        App::view,
    )
    .title("TalkOS")
    .subscription(App::subscription)
    .theme(App::theme)
    .window(window::Settings {
        size: last_size().unwrap_or(FIRST),
        min_size: Some(LEAST),
        position: window::Position::Centered,
        resizable: true,
        decorations: false,
        level: window::Level::AlwaysOnTop,
        platform_specific: window::settings::PlatformSpecific {
            application_id: "talkos-overlay".to_string(),
            ..Default::default()
        },
        ..window::Settings::default()
    })
    .run()
}

#[derive(Debug, Clone)]
enum Message {
    Connected(Result<(Shared, Arc<Welcome>), String>),
    Typed(String),
    Matched(Matches),
    Send,
    Say(String),
    Progress(Progress),
    Answered(Result<(Box<Reply>, Status), String>),
    Key(keyboard::Key),
    /// Time has passed, and this is how far things are.
    Tick(Option<Going>, Option<Going>),
    Stray(String),
    /// Pressed on the top line: the window comes along.
    Drag,
    /// Pressed on an edge.
    Pull(window::Direction),
    Resized(Size),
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
    suggestions: Vec<String>,
    status: Status,
    input: String,
    /// Where the text goes while it is typed, to be matched.
    typing: Option<std::sync::mpsc::Sender<String>>,
    matches: Matches,
    /// The match that Enter takes. None means the text itself.
    picked: Option<usize>,
    /// The conversation above the newest answer.
    past: Vec<Exchange>,
    /// What was asked, shown above the answer.
    asked: String,
    /// The answer as it arrives.
    streaming: String,
    doing: Option<String>,
    reply: Option<Reply>,
    busy: bool,
    /// The same, for the thread that asks how far things are.
    waiting: Arc<AtomicBool>,
    job: Option<Going>,
    download: Option<Going>,
    ticks: usize,
    said: Vec<String>,
    /// How far back the up arrow has gone.
    back: usize,
    /// How big the window is now, once it is known.
    size: KeptSize,
}

/// Written down when the window closes, however that happens.
#[derive(Default)]
struct KeptSize(Option<Size>);

impl Drop for KeptSize {
    fn drop(&mut self) {
        if let Some(size) = self.0 {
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

/// Something said, and what came back.
#[derive(Debug, Clone, Default)]
struct Exchange {
    asked: String,
    answer: String,
    details: Option<String>,
}

impl App {
    fn new(presses: Arc<Mutex<Option<mpsc::UnboundedReceiver<()>>>>) -> (Self, Task<Message>) {
        let connect = in_background(|send| {
            let client = Client::open(&paths::socket_path(), Some(paths::home_dir()));
            send(Message::Connected(client.map(|(client, welcome)| {
                (Shared(Arc::new(Mutex::new(client))), Arc::new(welcome))
            })));
        });
        // Typing has a line of its own to the service, and only the newest text
        // is worth an answer.
        let (typing, typed) = std::sync::mpsc::channel::<String>();
        let matching = in_background(move |send| {
            let mut client = None;
            while let Ok(mut text) = typed.recv() {
                while let Ok(newer) = typed.try_recv() {
                    text = newer;
                }
                if client.is_none() {
                    client = Client::for_typing(&paths::socket_path()).ok();
                }
                match client.as_mut().map(|client| client.typing(&text)) {
                    Some(Ok(matches)) => send(Message::Matched(matches)),
                    _ => client = None,
                }
            }
        });
        let waiting = Arc::new(AtomicBool::new(false));
        let watching = in_background({
            let waiting = Arc::clone(&waiting);
            move |send| watch(&waiting, send)
        });
        let presses = presses.lock().ok().and_then(|mut p| p.take());
        let toggles = presses.map_or_else(Task::none, |presses| {
            Task::stream(presses).map(|()| Message::Close)
        });
        let app = Self {
            greeting: "One moment…".to_string(),
            typing: Some(typing),
            waiting,
            ..Self::default()
        };
        (
            app,
            Task::batch([
                connect,
                toggles,
                matching,
                watching,
                operation::focus(INPUT),
            ]),
        )
    }

    fn theme(&self) -> Theme {
        Theme::custom(
            "TalkOS",
            iced::theme::Palette {
                background: PAPER,
                text: INK,
                primary: ACCENT,
                success: ACCENT,
                warning: CLOUD,
                danger: Color::from_rgb8(0xe5, 0x7a, 0x7a),
            },
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        iced::event::listen_with(|event, status, _| match event {
            Event::Window(window::Event::Resized(size)) => Some(Message::Resized(size)),
            Event::Keyboard(keyboard::Event::KeyPressed { key, text, .. }) => {
                match (key, text, status) {
                    // Typing goes to the line even after a click elsewhere.
                    (keyboard::Key::Character(_), Some(text), event::Status::Ignored) => {
                        Some(Message::Stray(text.to_string()))
                    }
                    (key, ..) => Some(Message::Key(key)),
                }
            }
            _ => None,
        })
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Connected(Ok((client, welcome))) => {
                self.client = Some(client);
                self.greeting = welcome.greeting.clone();
                self.suggestions = welcome.suggestions.clone();
                self.status = welcome.status;
                self.past = as_exchanges(&welcome.so_far);
                operation::snap_to_end(TALK)
            }
            Message::Connected(Err(e)) => {
                self.reply = Some(Reply::sorry(format!("I can't start: {e}")));
                Task::none()
            }
            Message::Tick(job, download) => {
                self.ticks += 1;
                self.job = job;
                self.download = download;
                Task::none()
            }
            Message::Drag => window::latest().and_then(window::drag),
            Message::Pull(direction) => {
                window::latest().and_then(move |id| window::drag_resize(id, direction))
            }
            Message::Resized(size) => {
                self.size.0 = Some(size);
                Task::none()
            }
            // What goes into the hidden box is matched with nothing.
            Message::Typed(typed) if self.hidden().is_some() || keys::is_a_key(&typed) => {
                self.input = typed;
                self.matches = Matches::default();
                Task::none()
            }
            Message::Typed(typed) => {
                if let Some(answer) = self.button_of(&typed) {
                    return self.say(answer);
                }
                self.input = typed;
                self.back = 0;
                self.match_input();
                Task::none()
            }
            Message::Matched(matches) => {
                // An answer to what has been typed over since is no use.
                if matches.typed == self.input {
                    self.picked = matches.sure.then_some(0);
                    self.matches = matches;
                }
                Task::none()
            }
            Message::Send if self.hidden().is_some() || keys::is_a_key(&self.input) => {
                self.say_hidden()
            }
            Message::Send => {
                let picked = self.picked.and_then(|i| self.shown_matches().get(i));
                let words = match picked {
                    Some(found) => found.say.clone(),
                    None => self.input.trim().to_string(),
                };
                self.say(words)
            }
            Message::Say(words) => self.say(words),
            Message::Progress(Progress::Doing(what)) => {
                self.doing = Some(what);
                Task::none()
            }
            Message::Progress(Progress::Text(piece)) => {
                self.doing = None;
                self.streaming.push_str(&piece);
                Task::none()
            }
            Message::Answered(answer) => {
                self.busy = false;
                self.job = None;
                self.waiting.store(false, Ordering::Relaxed);
                self.doing = None;
                let reply = match answer {
                    Ok((reply, status)) => {
                        // Another conversation starts with an empty window.
                        if status.conversation != self.status.conversation {
                            self.past.clear();
                        }
                        self.status = status;
                        let mut reply = *reply;
                        if let Some(talk) = reply.talk.take() {
                            self.past = as_exchanges(&talk);
                        }
                        reply
                    }
                    Err(e) => {
                        // The service may have restarted; the next press
                        // connects again.
                        self.client = None;
                        Reply::sorry(e)
                    }
                };
                if reply.step_aside && reply.ok && !reply.asks {
                    return iced::exit();
                }
                self.reply = Some(reply);
                Task::batch([operation::focus(INPUT), operation::snap_to_end(TALK)])
            }
            // One key to stop: first what is running, then the window.
            Message::Key(keyboard::Key::Named(key::Named::Escape)) if self.busy => {
                self.doing = Some("Stopping".to_string());
                in_background(|_| Client::stop(&paths::socket_path()))
            }
            Message::Key(keyboard::Key::Named(key::Named::Escape)) | Message::Close => iced::exit(),
            Message::Key(keyboard::Key::Named(
                named @ (key::Named::ArrowUp | key::Named::ArrowDown),
            )) if !self.shown_matches().is_empty() => {
                let count = self.shown_matches().len();
                self.picked = match (named, self.picked) {
                    (key::Named::ArrowDown, None) => Some(0),
                    (key::Named::ArrowDown, Some(i)) => Some((i + 1).min(count - 1)),
                    (_, Some(i)) => i.checked_sub(1),
                    (_, None) => None,
                };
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
            Message::Stray(text) => {
                if let Some(answer) = self.button_of(&text) {
                    return self.say(answer);
                }
                if text.chars().all(|c| !c.is_control()) {
                    self.input.push_str(&text);
                    self.match_input();
                }
                operation::focus(INPUT).chain(operation::move_cursor_to_end(INPUT))
            }
        }
    }

    /// While Paco waits for a yes or a no, the number of a button is enough.
    /// For any other question a number may be the answer itself.
    fn button_of(&self, typed: &str) -> Option<String> {
        let reply = self.reply.as_ref()?;
        let permission = reply.asks && reply.choices.first().is_some_and(|c| c.say == "yes");
        if !permission || !self.input.is_empty() || self.busy || typed.len() != 1 {
            return None;
        }
        let number = typed.parse::<usize>().ok()?.checked_sub(1)?;
        reply.choices.get(number).map(|choice| choice.say.clone())
    }

    /// What the hidden box asks for, while it is open.
    fn hidden(&self) -> Option<&str> {
        self.reply
            .as_ref()
            .and_then(|reply| reply.secret.as_deref())
    }

    fn match_input(&mut self) {
        self.picked = None;
        if self.hidden().is_some() {
            return;
        }
        if self.input.trim().is_empty() {
            self.matches = Matches::default();
        } else if let Some(typing) = &self.typing {
            let _ = typing.send(self.input.clone());
        }
    }

    /// Matches are for something new. While a question waits, the text is the
    /// answer to it.
    fn shown_matches(&self) -> &[Match] {
        let asked = self.reply.as_ref().is_some_and(|reply| reply.asks);
        if self.input.trim().is_empty() || self.busy || asked {
            return &[];
        }
        &self.matches.found
    }

    fn say(&mut self, words: String) -> Task<Message> {
        if words.is_empty() || self.busy {
            return Task::none();
        }
        self.said.push(words.clone());
        self.send(words.clone(), move |client, progress| {
            client.say(&words, progress)
        })
    }

    /// Hand over what is in the hidden box. It isn't kept here, not even for
    /// the up arrow, and the chat only shows that there was something.
    fn say_hidden(&mut self) -> Task<Message> {
        if self.input.trim().is_empty() || self.busy {
            return Task::none();
        }
        let secret = Secret::new(std::mem::take(&mut self.input));
        self.send(
            "••••••••".to_string(),
            move |client, progress| client.secret(secret, progress),
        )
    }

    fn send(
        &mut self,
        shown: String,
        ask: impl FnOnce(&mut Client, &mut dyn FnMut(Progress)) -> std::io::Result<(Reply, Status)>
            + Send
            + 'static,
    ) -> Task<Message> {
        let Some(Shared(client)) = self.client.clone() else {
            return Task::none();
        };
        if let Some(reply) = self.reply.take() {
            self.past.push(Exchange {
                asked: std::mem::take(&mut self.asked),
                answer: reply.text,
                details: reply.details,
            });
            let extra = self.past.len().saturating_sub(SHOWN);
            self.past.drain(..extra);
        }
        self.asked = shown;
        self.back = 0;
        self.input.clear();
        self.matches = Matches::default();
        self.picked = None;
        self.streaming.clear();
        self.busy = true;
        self.waiting.store(true, Ordering::Relaxed);
        let ask = in_background(move |send| {
            let mut client = client.lock().unwrap_or_else(|e| e.into_inner());
            let answer = ask(&mut client, &mut |progress| {
                send(Message::Progress(progress))
            })
            .map(|(reply, status)| (Box::new(reply), status))
            .map_err(|e| format!("I lost the connection: {e}. Close me and try again."));
            send(Message::Answered(answer));
        });
        Task::batch([ask, operation::snap_to_end(TALK)])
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

    fn view(&self) -> Element<'_, Message> {
        let (mode, color) = match self.status.mode {
            AiMode::Local => ("local", ACCENT),
            AiMode::Cloud => ("cloud", CLOUD),
            AiMode::Auto => ("local first", CLOUD),
        };
        // Each says how it is now, and a press is the same as saying it.
        let voice = if self.status.cloud_voice {
            small("Paco speaks from the cloud", "be quiet")
        } else if self.status.speaks {
            small("Paco speaks", "be quiet")
        } else {
            small("Paco is quiet", "talk to me")
        };
        let strip = row![
            small("chats", "show my chats"),
            small("new chat", "new chat"),
            small("window", "window options"),
            // The rest of the line is what to hold on to.
            mouse_area(container(space().width(Fill)).height(Fill).width(Fill))
                .on_press(Message::Drag)
                .interaction(mouse::Interaction::Grab),
            voice,
            text(mode).size(12).color(color),
        ]
        .height(26)
        .spacing(16)
        .align_y(iced::Center);
        let hidden = self.hidden();
        let field = text_input(hidden.unwrap_or("Say what you want"), &self.input)
            .secure(hidden.is_some() || keys::is_a_key(&self.input))
            .id(INPUT)
            .on_input(Message::Typed)
            .on_submit(Message::Send)
            .size(22)
            .padding(Padding::from([10, 4]))
            .style(|_, _| text_input::Style {
                background: Background::Color(PAPER),
                border: border::width(0),
                icon: FAINT,
                placeholder: FAINT,
                value: INK,
                selection: Color { a: 0.35, ..ACCENT },
            });
        let top = row![text("›").size(26).color(ACCENT), field,]
            .spacing(12)
            .align_y(iced::Center);

        let page = column![
            strip,
            container(top).height(60).align_y(iced::Center),
            self.answer()
        ]
        .padding(Padding::from([4, 20]));
        let page = container(page)
            .width(Fill)
            .height(Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(PAPER)),
                border: border::width(1).color(LINE),
                ..container::Style::default()
            });
        stack![page, edges()].into()
    }

    /// Apps, files and more that fit what is being typed.
    fn offers(&self) -> Element<'_, Message> {
        let rows = self.shown_matches().iter().enumerate().map(|(i, found)| {
            let picked = self.picked == Some(i);
            button(
                row![
                    text(&found.label).size(16).width(Fill),
                    text(&found.kind).size(12).color(FAINT),
                ]
                .align_y(iced::Center),
            )
            .width(Fill)
            .padding(Padding::from([9, 12]))
            .on_press(Message::Say(found.say.clone()))
            .style(move |_, status| {
                let lit = picked || matches!(status, button::Status::Hovered);
                button::Style {
                    background: lit.then_some(Background::Color(LINE)),
                    text_color: INK,
                    border: border::rounded(8),
                    ..button::Style::default()
                }
            })
            .into()
        });
        let hint = match self.picked {
            Some(_) => "Enter opens it. Down and up choose.",
            None => "Enter says it as it is. Down chooses one of these.",
        };
        column![
            column(rows).spacing(2).height(Fill),
            text(hint).size(12).color(FAINT),
            space().height(12),
        ]
        .spacing(8)
        .into()
    }

    /// Before anything is said: Paco, and a few things to say for whoever
    /// doesn't know where to start.
    fn hello<'a>(&'a self, mut body: Column<'a, Message>) -> Column<'a, Message> {
        body = body
            .push(text(&self.greeting).size(20))
            .push(space().height(6));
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
        let Some(going) = &self.download else {
            return space().into();
        };
        let line = text(&going.text).size(13).color(INK);
        if going.over {
            return line.into();
        }
        column![line, bar(going.share, self.ticks)]
            .spacing(6)
            .into()
    }

    fn answer(&self) -> Element<'_, Message> {
        if !self.shown_matches().is_empty() {
            return self.offers();
        }
        let mut body = column![].spacing(12).width(Fill);
        for exchange in &self.past {
            body = body.push(earlier(exchange));
        }
        if self.asked.is_empty() && self.reply.is_none() {
            return column![
                talk(self.hello(body)),
                self.on_its_way(),
                space().height(12),
            ]
            .into();
        }
        if !self.asked.is_empty() {
            body = body.push(text(&self.asked).size(14).color(FAINT));
        }
        let Some(reply) = &self.reply else {
            let line = match &self.doing {
                Some(doing) => text(format!("{doing}… Esc stops it."))
                    .size(17)
                    .color(FAINT),
                None if self.streaming.is_empty() => text("…").size(17).color(FAINT),
                None => text(&self.streaming).size(17),
            };
            body = body.push(line);
            if self.streaming.is_empty() {
                let share = self.job.as_ref().and_then(|job| job.share);
                body = body.push(bar(share, self.ticks));
                if let Some(job) = self.job.as_ref().filter(|job| !job.text.is_empty()) {
                    body = body.push(text(&job.text).size(12).font(Font::MONOSPACE).color(FAINT));
                }
            }
            return talk(body);
        };

        body = body.push(text(&reply.text).size(17));
        if let Some(details) = &reply.details {
            body = body.push(as_it_is(details));
        }
        let choices = reply.choices.iter().enumerate().map(|(i, choice)| {
            let label = format!("{}  {}", i + 1, choice.label);
            let main = reply.asks && choice.say == "yes";
            button(text(label).size(14))
                .padding(Padding::from([7, 14]))
                .on_press(Message::Say(choice.say.clone()))
                .style(move |_, status| choice_style(main, status))
                .into()
        });
        if !reply.chats.is_empty() {
            body = body.push(column(reply.chats.iter().map(chat_line)).spacing(2));
        }
        if !reply.choices.is_empty() {
            body = body.push(column(choices).spacing(6));
        }

        // Who answered, how fast, and from what.
        let color = match reply.source {
            Source::Cloud(_) => CLOUD,
            _ => FAINT,
        };
        let took = match reply.took_ms {
            ms if ms < 1000 => format!("{ms} ms"),
            ms => format!("{:.1} s", ms as f64 / 1000.0),
        };
        let mut footer = format!("{} · {took}", reply.source.label());
        if !reply.evidence.is_empty() {
            footer = format!("from {} · {footer}", reply.evidence.join(", "));
        }
        column![
            talk(body),
            self.on_its_way(),
            text(footer).size(12).color(color),
            space().height(12),
        ]
        .spacing(8)
        .into()
    }
}

/// A word to press, at the top.
fn small<'a>(label: &'a str, say: &'a str) -> Element<'a, Message> {
    button(text(label).size(12))
        .padding(Padding::from([3, 0]))
        .on_press(Message::Say(say.to_string()))
        .style(|_, status| button::Style {
            background: None,
            text_color: match status {
                button::Status::Hovered | button::Status::Pressed => INK,
                _ => FAINT,
            },
            ..button::Style::default()
        })
        .into()
}

/// One chat in the list: a press opens it, and another one deletes it.
fn chat_line(chat: &ChatLine) -> Element<'_, Message> {
    let title = row![
        text(&chat.title).size(15).width(Fill),
        text(if chat.open { "this one" } else { &chat.when })
            .size(12)
            .color(FAINT),
    ]
    .spacing(12)
    .align_y(iced::Center);
    let plain = |hovered: Option<Color>| {
        move |_: &Theme, status: button::Status| {
            let lit = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: lit.then_some(Background::Color(LINE)),
                text_color: hovered.filter(|_| lit).unwrap_or(INK),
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
        button(text("delete").size(12))
            .padding(Padding::from([9, 12]))
            .on_press(Message::Say(format!("delete chat {}", chat.id)))
            .style(plain(Some(CLOUD))),
    ]
    .align_y(iced::Center)
    .into()
}

/// Thin borders to pull at, above everything else. What is between them lets
/// presses through.
fn edges() -> Element<'static, Message> {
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
    column![
        row![
            edge(thin, thin, NorthWest, ResizingDiagonallyDown),
            edge(Fill, thin, North, ResizingVertically),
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
            edge(Fill, thin, South, ResizingVertically),
            edge(thin, thin, SouthEast, ResizingDiagonallyDown),
        ],
    ]
    .into()
}

fn as_exchanges(talk: &[(String, String)]) -> Vec<Exchange> {
    talk.iter()
        .map(|(asked, answer)| Exchange {
            asked: asked.clone(),
            answer: answer.clone(),
            details: None,
        })
        .collect()
}

/// The conversation, with the newest part in view and a bar to look back.
fn talk(body: Column<'_, Message>) -> Element<'_, Message> {
    let bar = scrollable::Scrollbar::new()
        .width(6)
        .scroller_width(6)
        .spacing(10);
    scrollable(body)
        .id(TALK)
        .height(Fill)
        .direction(scrollable::Direction::Vertical(bar))
        .into()
}

/// An exchange from before: readable, without its buttons.
fn earlier(exchange: &Exchange) -> Element<'_, Message> {
    let mut body = column![].spacing(6).width(Fill);
    if !exchange.asked.is_empty() {
        body = body.push(text(&exchange.asked).size(14).color(FAINT));
    }
    body = body.push(text(&exchange.answer).size(16));
    if let Some(details) = &exchange.details {
        body = body.push(as_it_is(details));
    }
    body.push(space().height(8)).into()
}

/// Commands and their output.
fn as_it_is(details: &str) -> Element<'_, Message> {
    container(text(details).size(13).font(Font::MONOSPACE))
        .padding(12)
        .width(Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(INSET)),
            border: border::rounded(8),
            ..container::Style::default()
        })
        .into()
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
            row![part(done, ACCENT), part(PARTS - done, LINE)]
        }
        None => {
            // A short piece that goes back and forth.
            const PIECE: u16 = 220;
            let way = usize::from(PARTS - PIECE);
            let at = ticks * 45 % (2 * way);
            let at = at.min(2 * way - at) as u16;
            row![
                part(at, LINE),
                part(PIECE, ACCENT),
                part(PARTS - PIECE - at, LINE)
            ]
        }
    };
    bar.width(Fill).into()
}

/// Ask how far things are while someone waits or a model is on its way. Does
/// nothing the rest of the time.
fn watch(waiting: &AtomicBool, send: &dyn Fn(Message)) {
    let mut client = None;
    let (mut job, mut download) = (None, None);
    let mut round = 0usize;
    loop {
        std::thread::sleep(Duration::from_millis(120));
        round = round.wrapping_add(1);
        let someone_waits = waiting.load(Ordering::Relaxed);
        let coming = download.as_ref().is_some_and(|d: &Going| !d.over);
        // Every half second, or every two when nothing is known to go on.
        let every = if someone_waits || coming { 4 } else { 16 };
        if round.is_multiple_of(every) {
            if client.is_none() {
                client = Client::for_typing(&paths::socket_path()).ok();
            }
            match client.as_mut().map(Client::going) {
                Some(Ok(now)) => {
                    // How the last download ended is only news once.
                    let news = coming || now.1.as_ref().is_some_and(|d| !d.over);
                    let changed = now.1 != download;
                    job = now.0;
                    download = now.1;
                    if news && changed && !someone_waits {
                        send(Message::Tick(None, download.clone()));
                    }
                }
                _ => client = None,
            }
        }
        if someone_waits || download.as_ref().is_some_and(|d| !d.over) {
            let shown = download.clone().filter(|d| !d.over);
            send(Message::Tick(job.clone(), shown));
        }
    }
}

fn choice_style(main: bool, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let (background, ink, line) = match (main, hovered) {
        (true, false) => (ACCENT, INSET, ACCENT),
        (true, true) => (Color::from_rgb8(0x7a, 0xd9, 0xc7), INSET, ACCENT),
        (false, false) => (PAPER, INK, LINE),
        (false, true) => (LINE, INK, LINE),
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
