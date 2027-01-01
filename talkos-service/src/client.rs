// ============================================================================
// File: talkos-service/src/client.rs
// Module: Client (line to the service)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Talking to the assistant from a terminal or a window.
//
// The assistant lives in the service, talkosd. The programs that people see
// are only clients: they send one line of JSON over a Unix socket and read
// lines of JSON back (protocol.rs). This file hides that behind functions.
//
//   - Without a service: `open` falls back to an assistant inside this process
//     (`Client::Own`), so TalkOS works there too.
//   - One line, one answer: a line that waits for an answer can not carry
//     anything else. So stopping, answering a question and typing each use a
//     connection of their own.
//   - After a restart of the service a client connects again by itself. Three
//     errors tell the caller what became of the words: `Updated`,
//     `PrivateOver` and `NeverHeard`.
// ============================================================================

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use talkos_core::core::assistant::asked_there::Here;
use talkos_core::core::assistant::get_model::Going;
use talkos_core::core::assistant::matches::Matches;
use talkos_core::core::assistant::menu::{Icon, Menu};
use talkos_core::core::assistant::said_at::Said;
use talkos_core::core::assistant::{Assistant, Progress, Reply, Session, Status};
use talkos_core::core::exec::answers::{self, Question};
use talkos_core::core::exec::journal::Record;
use talkos_core::core::exec::runner;
use talkos_core::core::keys::{wipe, Secret};
use talkos_core::t;

use crate::protocol::{FromService, OnPlayer, OnTimer, ToService};
use talkos_core::core::desktop::players::OnAir;
use talkos_core::core::timers::Timer;
use talkos_core::core::what_he_read::Round;

// ============================================================================
// Public API: The Client and What It Tells
// ============================================================================

/// A line to the assistant: the running service, or one of our own when the
/// service isn't there.
pub enum Client {
    Service {
        reader: BufReader<UnixStream>,
        writer: UnixStream,
        socket: PathBuf,
        cwd: Option<PathBuf>,
        /// The chat was a private one, the last time that was known.
        /// Needed after a restart of the service, to tell that a private chat
        /// is gone.
        private: bool,
    },
    Own(Box<(Assistant, Session)>),
}

/// What is going on right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Now {
    /// The command that someone waits for.
    pub job: Option<Going>,
    /// The model that is on its way here.
    pub download: Option<Going>,
    /// What the command waits for.
    pub question: Option<Question>,
    /// What counts down, runs or rings.
    pub timers: Vec<Timer>,
    /// What plays while its window is out of sight.
    pub on_air: Option<OnAir>,
    /// Pictures that stand beside the time, as things are now.
    pub beside: Vec<Icon>,
    /// How long one click is enough for the administrator's work, in seconds.
    pub open_for: Option<u64>,
}

impl Now {
    /// The same for this process, when it does the work itself. Only the
    /// running command and its question are known here, and the rest stays
    /// empty.
    pub fn here() -> Self {
        Self {
            job: runner::live().map(|live| Going {
                text: match runner::finishes_a_package() {
                    true => t!("runner.finishing_a_package").to_string(),
                    false => live.line,
                },
                command: live.command,
                output: live.output,
                share: live.bar,
                over: false,
            }),
            download: None,
            question: answers::question(),
            timers: Vec::new(),
            on_air: None,
            beside: Vec::new(),
            open_for: None,
        }
    }
}

// ============================================================================
// Public API: Errors the Caller Can Tell Apart
// ============================================================================

/// The service was updated while this program was still running, so the two no
/// longer speak the same language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Updated;

impl Updated {
    /// Whether `error` means this. An answer that can not be read counts as
    /// well, because that is what another version sounds like.
    pub fn is(error: &std::io::Error) -> bool {
        error
            .get_ref()
            .is_some_and(|inner| inner.is::<Updated>() || inner.is::<serde_json::Error>())
    }
}

impl std::fmt::Display for Updated {
    /// Writes the text that a person may see.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("I was just updated, and this is still the version from before")
    }
}

impl std::error::Error for Updated {}

/// The service was restarted, and the private chat went with it. What was said
/// next was meant for that chat, so it wasn't sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrivateOver;

impl PrivateOver {
    /// Whether `error` means this.
    pub fn is(error: &std::io::Error) -> bool {
        error
            .get_ref()
            .is_some_and(|inner| inner.is::<PrivateOver>())
    }
}

impl std::fmt::Display for PrivateOver {
    /// Writes the text that a person may see.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "I was restarted, so the private chat is gone. I didn't send what you just typed, \
             because this is the usual chat again",
        )
    }
}

impl std::error::Error for PrivateOver {}

/// It never reached the service, so asking once more does nothing twice.
///
/// It holds the error that was the reason.
#[derive(Debug)]
pub struct NeverHeard(std::io::Error);

impl NeverHeard {
    /// Whether `error` means this.
    pub fn is(error: &std::io::Error) -> bool {
        error
            .get_ref()
            .is_some_and(|inner| inner.is::<NeverHeard>())
    }

    /// Wraps `error` into this one. `Updated` and `PrivateOver` say more than
    /// this one does, and stay what they are.
    fn of(error: std::io::Error) -> std::io::Error {
        match Updated::is(&error) || PrivateOver::is(&error) {
            true => error,
            false => std::io::Error::other(Self(error)),
        }
    }
}

impl std::fmt::Display for NeverHeard {
    /// Writes the text of the error inside.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for NeverHeard {}

/// What the service says when a client connects.
#[derive(Debug)]
pub struct Welcome {
    pub greeting: String,
    pub suggestions: Vec<String>,
    pub so_far: Vec<Said>,
    pub status: Status,
    /// The version of the service.
    pub version: String,
    /// There is something in the greeting that has to be seen.
    pub news: bool,
    /// There may be more to say, and [`Client::by_the_way`] says it.
    pub more: bool,
}

// ============================================================================
// Initialization: Connecting
// ============================================================================

/// Start the service of this person, when it isn't running. Everything works
/// without it, except for what happens by itself.
///
/// Returns true if it was started. A program with a socket or a data folder of
/// its own, like a test, never starts the real service.
fn wake() -> bool {
    let one_of_its_own = ["TALKOS_SOCKET", "TALKOS_DATA_DIR"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
    if one_of_its_own || !Path::new("/usr/bin/talkosd").exists() {
        return false;
    }
    std::process::Command::new("systemctl")
        .args(["--user", "--quiet", "start", "talkosd.service"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

impl Client {
    /// Connect to the service at `socket`, and show what it says.
    ///
    /// The error is `PermissionDenied` when the service does not want to hear
    /// from this program.
    pub fn connect(socket: &Path, cwd: Option<PathBuf>) -> std::io::Result<(Self, Welcome)> {
        Self::greet(socket, cwd, false)
    }

    /// Connects once, without waiting, and says hello. With `in_passing` the
    /// hello asks for no greeting, because nobody would see it.
    fn greet(
        socket: &Path,
        cwd: Option<PathBuf>,
        in_passing: bool,
    ) -> std::io::Result<(Self, Welcome)> {
        let stream = UnixStream::connect(socket)?;
        let mut client = Client::Service {
            // `try_clone` gives a second handle for the same connection, one
            // to read from and one to write to.
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
            socket: socket.to_path_buf(),
            cwd: cwd.clone(),
            private: false,
        };
        client.send(&ToService::Hello { cwd, in_passing })?;
        match client.receive()? {
            FromService::Hello {
                greeting,
                suggestions,
                so_far,
                status,
                version,
                news,
                more,
            } => Ok((
                client.in_private(status.private),
                Welcome {
                    greeting,
                    suggestions,
                    so_far,
                    status,
                    version,
                    news,
                    more,
                },
            )),
            // It doesn't want to hear from this one, and says why.
            FromService::Reply(no) => Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                no.text,
            )),
            _ => Err(std::io::Error::other("the service gave an odd answer")),
        }
    }

    /// Connect to the service, waiting a moment for it to come up, and fall
    /// back to an assistant inside this process.
    ///
    /// The error is a text for the person.
    pub fn open(socket: &Path, cwd: Option<PathBuf>) -> Result<(Self, Welcome), String> {
        Self::open_as(socket, cwd, false)
    }

    /// Finds the service again after it went away. The work is never done in
    /// this process instead: the other one may only be slow to start.
    ///
    /// It tries for about half a minute, and gives up at once if the service
    /// was updated or says no.
    pub fn come_back(socket: &Path, cwd: Option<PathBuf>) -> std::io::Result<(Self, Welcome)> {
        let mut last = std::io::Error::other("not connected");
        for attempt in 0..300 {
            match Self::greet(socket, cwd.clone(), true) {
                Ok((_, welcome)) if welcome.version != env!("CARGO_PKG_VERSION") => {
                    return Err(std::io::Error::other(Updated));
                }
                Ok(connected) => return Ok(connected),
                Err(e) if Updated::is(&e) => return Err(std::io::Error::other(Updated)),
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Err(e),
                Err(e) => last = e,
            }
            // It comes back by itself after a restart. When it was stopped,
            // it has to be asked.
            if attempt == 30 {
                wake();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(last)
    }

    /// For one thing only. The hello is empty, because nobody sees it.
    ///
    /// For the rest it is like `open`.
    pub fn open_in_passing(socket: &Path, cwd: Option<PathBuf>) -> Result<Self, String> {
        Self::open_as(socket, cwd, true).map(|(client, _)| client)
    }

    /// Does the work for `open` and `open_in_passing`: first the service that
    /// is there, then one that is started for this, then an assistant of our
    /// own.
    fn open_as(
        socket: &Path,
        cwd: Option<PathBuf>,
        in_passing: bool,
    ) -> Result<(Self, Welcome), String> {
        for attempt in 0..4 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(150));
            }
            match Self::greet(socket, cwd.clone(), in_passing) {
                Ok(connected) => return Ok(connected),
                // It is there and says no. Doing the work here instead would
                // be a way around that.
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    return Err(e.to_string());
                }
                Err(_) => {}
            }
            // No socket means that nothing is listening, so there is nothing
            // to wait for.
            if !socket.exists() {
                break;
            }
        }
        if wake() {
            // It reads what it knows before it listens.
            for _ in 0..50 {
                if let Ok(connected) = Self::greet(socket, cwd.clone(), in_passing) {
                    return Ok(connected);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        let mut assistant = crate::assistant()?;
        let (greeting, news) = match in_passing {
            true => {
                assistant.hello_in_passing();
                (String::new(), false)
            }
            false => assistant.hello(),
        };
        let welcome = Welcome {
            greeting,
            news,
            more: false,
            suggestions: assistant.suggestions(),
            so_far: assistant.so_far(crate::server::SHOWN_BEFORE),
            status: assistant.status(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        };
        let session = Session::in_folder(cwd);
        Ok((Client::Own(Box::new((assistant, session))), welcome))
    }

    // ============================================================================
    // Public API: Over a Line of Its Own
    // ============================================================================

    /// A line only for [`Client::typing`]. It says no hello, which would wait
    /// for the assistant.
    pub fn for_typing(socket: &Path) -> std::io::Result<Self> {
        let stream = UnixStream::connect(socket)?;
        Ok(Client::Service {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
            socket: socket.to_path_buf(),
            cwd: None,
            private: false,
        })
    }

    /// What the text so far may become. Use a client of its own for this, so
    /// that it never waits for an answer.
    pub fn typing(&mut self, text: &str) -> std::io::Result<Matches> {
        self.send(&ToService::Typing(text.to_string()))?;
        match self.receive()? {
            FromService::Matches(matches) => Ok(matches),
            _ => Err(std::io::Error::other("the service gave an odd answer")),
        }
    }

    /// Commands that ran before and fit these words, the newest first.
    ///
    /// `counts_to_24` says how the times beside them are written.
    pub fn earlier(&mut self, text: &str, counts_to_24: bool) -> std::io::Result<Matches> {
        self.send(&ToService::Earlier(text.to_string(), counts_to_24))?;
        match self.receive()? {
            FromService::Matches(matches) => Ok(matches),
            _ => Err(std::io::Error::other("the service gave an odd answer")),
        }
    }

    /// What the model read for the answer with this number, round by round, over
    /// a line of its own. It is empty when that isn't kept any more.
    pub fn what_he_read(socket: &Path, id: i64) -> std::io::Result<Vec<Round>> {
        let mut client = Self::for_typing(socket)?;
        client.send(&ToService::WhatHeRead(id))?;
        match client.receive()? {
            FromService::WhatHeRead(rounds) => Ok(rounds),
            _ => Err(std::io::Error::other("the service gave an odd answer")),
        }
    }

    /// The same into a file on the desktop. Returns where it is, or why there is
    /// none.
    pub fn save_what_he_read(socket: &Path, id: i64) -> Result<String, String> {
        let asked = || -> std::io::Result<Result<String, String>> {
            let mut client = Self::for_typing(socket)?;
            client.send(&ToService::SaveWhatHeRead(id))?;
            match client.receive()? {
                FromService::Saved(saved) => Ok(saved),
                _ => Err(std::io::Error::other("the service gave an odd answer")),
            }
        };
        asked().unwrap_or_else(|e| Err(e.to_string()))
    }

    /// How far things are, and what a command asks. Needs a client of its own,
    /// like typing.
    pub fn going(&mut self) -> std::io::Result<Now> {
        self.send(&ToService::Going)?;
        match self.receive()? {
            FromService::Going {
                job,
                download,
                question,
                timers,
                on_air,
                beside,
                open_for,
            } => Ok(Now {
                job,
                download,
                question: question.map(|question| *question),
                timers,
                on_air,
                beside,
                open_for,
            }),
            _ => Err(std::io::Error::other("the service gave an odd answer")),
        }
    }

    /// What else there is to say with the hello, and what is worth saying to
    /// it. Over a line of its own, because looking around takes a while.
    pub fn by_the_way(socket: &Path) -> Option<(String, Vec<String>)> {
        let mut client = Self::for_typing(socket).ok()?;
        client.send(&ToService::ByTheWay).ok()?;
        match client.receive().ok()? {
            FromService::ByTheWay(says) => says,
            _ => None,
        }
    }

    /// A question about what runs right now, over a line of its own. Nothing
    /// when it is about something else, or nothing runs.
    pub fn aside(socket: &Path, text: &str) -> Option<Reply> {
        let mut client = Self::for_typing(socket).ok()?;
        client.send(&ToService::Aside(text.to_string())).ok()?;
        match client.receive().ok()? {
            FromService::Aside(answer) => answer.map(|reply| *reply),
            _ => None,
        }
    }

    /// Stop what is running. Goes over a line of its own, because the usual
    /// one is waiting for the answer.
    ///
    /// What runs in this process is stopped too.
    pub fn stop(socket: &Path) {
        runner::stop();
        if let Ok(mut stream) = UnixStream::connect(socket) {
            let line = serde_json::to_string(&ToService::Stop).unwrap_or_default();
            let _ = stream.write_all(format!("{line}\n").as_bytes());
        }
    }

    /// A button beside a timer. Over a line of its own too, so that it works
    /// while an answer is on its way.
    pub fn on_timer(socket: &Path, id: i64, what: OnTimer) {
        if let Ok(mut stream) = UnixStream::connect(socket) {
            let line = serde_json::to_string(&ToService::Timer(id, what)).unwrap_or_default();
            let _ = stream.write_all(format!("{line}\n").as_bytes());
        }
    }

    /// A button beside what plays, the same way.
    pub fn on_player(socket: &Path, what: OnPlayer) {
        if let Ok(mut stream) = UnixStream::connect(socket) {
            let line = serde_json::to_string(&ToService::Player(what)).unwrap_or_default();
            let _ = stream.write_all(format!("{line}\n").as_bytes());
        }
    }

    /// The button beside the time that is left. The same way.
    pub fn lock_now(socket: &Path) {
        if let Ok(mut stream) = UnixStream::connect(socket) {
            let line = serde_json::to_string(&ToService::LockNow).unwrap_or_default();
            let _ = stream.write_all(format!("{line}\n").as_bytes());
        }
    }

    /// What ran in the window goes on the list of commands.
    pub fn had_the_window(socket: &Path, record: Record) {
        if let Ok(mut stream) = UnixStream::connect(socket) {
            let line = serde_json::to_string(&ToService::HadTheWindow(record)).unwrap_or_default();
            let _ = stream.write_all(format!("{line}\n").as_bytes());
        }
    }

    /// Bring a running command what it asked for. Over a line of its own too.
    ///
    /// `id` is the number of the question, and `text` is wiped from memory
    /// after it was sent. If this process itself asked, nothing is sent at
    /// all.
    pub fn answer(socket: &Path, id: u64, text: &Secret) {
        if answers::answer(id, text) {
            return;
        }
        if let Ok(mut stream) = UnixStream::connect(socket) {
            let message = ToService::Answer {
                id,
                text: text.clone(),
            };
            let mut line = serde_json::to_string(&message).unwrap_or_default();
            line.push('\n');
            let _ = stream.write_all(line.as_bytes());
            wipe(&mut line);
        }
    }

    // ============================================================================
    // Public API: Saying Something
    // ============================================================================

    /// Says something to the assistant and waits for the answer. `on_progress`
    /// is called for each piece of news on the way. Returns the answer, and
    /// how things are after it.
    pub fn say(
        &mut self,
        text: &str,
        on_progress: &mut dyn FnMut(Progress),
    ) -> std::io::Result<(Reply, Status)> {
        if let Client::Own(own) = self {
            let (assistant, session) = own.as_mut();
            let reply = assistant.handle(session, text, on_progress);
            return Ok((reply, assistant.status()));
        }
        self.wait_for_answer(ToService::Say(text.to_string()), on_progress)
    }

    /// A command that was typed before, once more.
    pub fn run_again(
        &mut self,
        text: &str,
        on_progress: &mut dyn FnMut(Progress),
    ) -> std::io::Result<(Reply, Status)> {
        if let Client::Own(own) = self {
            let (assistant, session) = own.as_mut();
            let reply = assistant.run_again(session, text, on_progress);
            return Ok((reply, assistant.status()));
        }
        self.wait_for_answer(ToService::Again(text.to_string()), on_progress)
    }

    /// Something was let go over the window or the taco.
    ///
    /// `files` are their paths.
    pub fn is_here(
        &mut self,
        files: Vec<String>,
        on_progress: &mut dyn FnMut(Progress),
    ) -> std::io::Result<(Reply, Status)> {
        if let Client::Own(own) = self {
            let (assistant, session) = own.as_mut();
            let reply = assistant.is_here(session, &files);
            return Ok((reply, assistant.status()));
        }
        self.wait_for_answer(ToService::Here(files), on_progress)
    }

    /// Something said with pictures beside it.
    ///
    /// `pictures` are their paths.
    pub fn say_with(
        &mut self,
        pictures: Vec<String>,
        text: &str,
        on_progress: &mut dyn FnMut(Progress),
    ) -> std::io::Result<(Reply, Status)> {
        if let Client::Own(own) = self {
            let (assistant, session) = own.as_mut();
            let reply = assistant.handle_with(session, &pictures, text, on_progress);
            return Ok((reply, assistant.status()));
        }
        self.wait_for_answer(ToService::With(pictures, text.to_string()), on_progress)
    }

    /// What can be set, and how it is now.
    pub fn menu(&mut self) -> std::io::Result<Menu> {
        if let Client::Own(own) = self {
            return Ok(own.0.menu());
        }
        if self.send(&ToService::Menu).is_err() {
            self.reconnect()?;
            self.send(&ToService::Menu)?;
        }
        loop {
            if let FromService::Menu(menu) = self.receive()? {
                return Ok(menu);
            }
        }
    }

    /// Picked in the menu, which is the same as saying it, outside the chat.
    ///
    /// `say` are the words that belong to what was picked.
    pub fn pick(&mut self, say: &str) -> std::io::Result<(Reply, Status)> {
        if let Client::Own(own) = self {
            let (assistant, session) = own.as_mut();
            let reply = assistant.picked_in_the_menu(session, say, &mut |_| {});
            return Ok((reply, assistant.status()));
        }
        self.wait_for_answer(ToService::Pick(say.to_string()), &mut |_| {})
    }

    /// Pressed in the menu, with an answer for the chat.
    ///
    /// `say` are the words that belong to the button. `on_progress` is called
    /// for each piece of news on the way.
    pub fn press(
        &mut self,
        say: &str,
        on_progress: &mut dyn FnMut(Progress),
    ) -> std::io::Result<(Reply, Status)> {
        if let Client::Own(own) = self {
            let (assistant, session) = own.as_mut();
            let reply = assistant.pressed_in_the_menu(session, say, on_progress);
            return Ok((reply, assistant.status()));
        }
        self.wait_for_answer(ToService::Press(say.to_string()), on_progress)
    }

    /// Typed into the line of the menu.
    ///
    /// `here` says what the menu was showing.
    pub fn ask_there(&mut self, here: Here, text: &str) -> std::io::Result<(Reply, Status)> {
        if let Client::Own(own) = self {
            let (assistant, session) = own.as_mut();
            let reply = assistant.asked_in_the_menu(session, &here, text, &mut |_| {});
            return Ok((reply, assistant.status()));
        }
        self.wait_for_answer(ToService::AskThere(here, text.to_string()), &mut |_| {})
    }

    /// What was typed into the hidden box that a reply asked for.
    ///
    /// It is wiped from memory after it was sent.
    pub fn secret(
        &mut self,
        secret: Secret,
        on_progress: &mut dyn FnMut(Progress),
    ) -> std::io::Result<(Reply, Status)> {
        if let Client::Own(own) = self {
            let (assistant, session) = own.as_mut();
            let reply = assistant.handle_secret(session, &secret, on_progress);
            return Ok((reply, assistant.status()));
        }
        self.wait_for_answer(ToService::Secret(secret), on_progress)
    }

    // ============================================================================
    // Internal Helpers
    // ============================================================================

    /// Sends a message and reads until the answer to it is there. Progress
    /// goes to `on_progress`, and a status on the way is kept and returned
    /// with the answer.
    fn wait_for_answer(
        &mut self,
        message: ToService,
        on_progress: &mut dyn FnMut(Progress),
    ) -> std::io::Result<(Reply, Status)> {
        // The service may have been restarted since. What couldn't be sent was
        // never heard, so saying it again is safe.
        if self.send(&message).is_err() {
            self.reconnect().map_err(NeverHeard::of)?;
            self.send(&message).map_err(NeverHeard::of)?;
        }
        let mut now = Status::default();
        loop {
            match self.receive()? {
                FromService::Progress(progress) => on_progress(progress),
                FromService::Status(status) => {
                    now = status;
                    if let Client::Service { private, .. } = self {
                        *private = now.private;
                    }
                }
                FromService::Reply(reply) => return Ok((*reply, now)),
                // None of these is an answer to what was sent here, so they
                // are passed over.
                FromService::Hello { .. }
                | FromService::Matches(_)
                | FromService::Menu(_)
                | FromService::Aside(_)
                | FromService::WhatHeRead(_)
                | FromService::Saved(_)
                | FromService::ByTheWay(_)
                | FromService::Going { .. } => {}
            }
        }
    }

    /// Returns the same client with a note whether its chat is a private one.
    fn in_private(mut self, is: bool) -> Self {
        if let Client::Service { private, .. } = &mut self {
            *private = is;
        }
        self
    }

    /// Waits a few seconds for a service that is on its way back, and connects
    /// to it.
    ///
    /// The error is `Updated` if another version came back, and `PrivateOver`
    /// if a private chat was lost with the old one. In that case the new
    /// connection is kept, so that the next message goes through.
    fn reconnect(&mut self) -> std::io::Result<()> {
        let Client::Service {
            socket,
            cwd,
            private,
            ..
        } = self
        else {
            return Ok(());
        };
        // Copies, because `self` is written to below while these are still
        // needed.
        let (socket, cwd, was_private) = (socket.clone(), cwd.clone(), *private);
        let mut last = std::io::Error::other("not connected");
        for _ in 0..50 {
            match Self::greet(&socket, cwd.clone(), true) {
                Ok((_, welcome)) if welcome.version != env!("CARGO_PKG_VERSION") => {
                    return Err(std::io::Error::other(Updated));
                }
                Ok((client, welcome)) => {
                    *self = client;
                    return match was_private && !welcome.status.private {
                        true => Err(std::io::Error::other(PrivateOver)),
                        false => Ok(()),
                    };
                }
                // Waiting longer doesn't make it speak the old language.
                Err(e) if Updated::is(&e) => return Err(std::io::Error::other(Updated)),
                Err(e) => last = e,
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(last)
    }

    /// Sends one message as one line of JSON. Without a connection, for an
    /// assistant of our own, it does nothing.
    fn send(&mut self, message: &ToService) -> std::io::Result<()> {
        let Client::Service { writer, .. } = self else {
            return Ok(());
        };
        let mut line = serde_json::to_string(message)?;
        line.push('\n');
        let sent = writer.write_all(line.as_bytes());
        // The line holds the password in plain text, so it does not stay in
        // memory.
        if matches!(message, ToService::Secret(_) | ToService::Answer { .. }) {
            wipe(&mut line);
        }
        sent
    }

    /// Waits for one line and reads it as a message. A closed connection gives
    /// `UnexpectedEof`, and a line that is no message gives an error of its
    /// own.
    fn receive(&mut self) -> std::io::Result<FromService> {
        let Client::Service { reader, .. } = self else {
            return Err(std::io::Error::other("not connected"));
        };
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(serde_json::from_str(&line)?)
    }
}

// END OF FILE
