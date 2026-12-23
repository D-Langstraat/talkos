//! Talking to the assistant from a terminal or a window.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use talkos_core::core::assistant::get_model::Going;
use talkos_core::core::assistant::matches::Matches;
use talkos_core::core::assistant::said_at::Said;
use talkos_core::core::assistant::{Assistant, Progress, Reply, Session, Status};
use talkos_core::core::exec::runner;
use talkos_core::core::keys::Secret;

use crate::protocol::{FromService, ToService};

/// A line to the assistant: the running service, or one of our own when the
/// service isn't there.
pub enum Client {
    Service {
        reader: BufReader<UnixStream>,
        writer: UnixStream,
        socket: PathBuf,
        cwd: Option<PathBuf>,
    },
    Own(Box<(Assistant, Session)>),
}

#[derive(Debug)]
pub struct Welcome {
    pub greeting: String,
    pub suggestions: Vec<String>,
    pub so_far: Vec<Said>,
    pub status: Status,
}

impl Client {
    /// Connect to the service at `socket`.
    pub fn connect(socket: &Path, cwd: Option<PathBuf>) -> std::io::Result<(Self, Welcome)> {
        let stream = UnixStream::connect(socket)?;
        let mut client = Client::Service {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
            socket: socket.to_path_buf(),
            cwd: cwd.clone(),
        };
        client.send(&ToService::Hello { cwd })?;
        match client.receive()? {
            FromService::Hello {
                greeting,
                suggestions,
                so_far,
                status,
            } => Ok((
                client,
                Welcome {
                    greeting,
                    suggestions,
                    so_far,
                    status,
                },
            )),
            _ => Err(std::io::Error::other("the service gave an odd answer")),
        }
    }

    /// Connect to the service, waiting a moment for it to come up, and fall
    /// back to an assistant inside this process.
    pub fn open(socket: &Path, cwd: Option<PathBuf>) -> Result<(Self, Welcome), String> {
        for attempt in 0..4 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(150));
            }
            if let Ok(connected) = Self::connect(socket, cwd.clone()) {
                return Ok(connected);
            }
            if !socket.exists() {
                break;
            }
        }
        let assistant = crate::assistant()?;
        let welcome = Welcome {
            greeting: assistant.greeting(),
            suggestions: assistant.suggestions(),
            so_far: assistant.so_far(crate::server::SHOWN_BEFORE),
            status: assistant.status(),
        };
        let session = Session::in_folder(cwd);
        Ok((Client::Own(Box::new((assistant, session))), welcome))
    }

    /// A line only for [`Client::typing`]. It says no hello, which would wait
    /// for the assistant.
    pub fn for_typing(socket: &Path) -> std::io::Result<Self> {
        let stream = UnixStream::connect(socket)?;
        Ok(Client::Service {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
            socket: socket.to_path_buf(),
            cwd: None,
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

    /// How far the running command is, and the download. Needs a client of its
    /// own, like typing.
    pub fn going(&mut self) -> std::io::Result<(Option<Going>, Option<Going>)> {
        self.send(&ToService::Going)?;
        match self.receive()? {
            FromService::Going { job, download } => Ok((job, download)),
            _ => Err(std::io::Error::other("the service gave an odd answer")),
        }
    }

    /// Stop what is running. Goes over a line of its own, because the usual
    /// one is waiting for the answer.
    pub fn stop(socket: &Path) {
        runner::stop();
        if let Ok(mut stream) = UnixStream::connect(socket) {
            let line = serde_json::to_string(&ToService::Stop).unwrap_or_default();
            let _ = stream.write_all(format!("{line}\n").as_bytes());
        }
    }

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

    /// What was typed into the hidden box that a reply asked for.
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

    fn wait_for_answer(
        &mut self,
        message: ToService,
        on_progress: &mut dyn FnMut(Progress),
    ) -> std::io::Result<(Reply, Status)> {
        // The service may have been restarted since. What couldn't be sent was
        // never heard, so saying it again is safe.
        if self.send(&message).is_err() {
            self.reconnect()?;
            self.send(&message)?;
        }
        let mut now = Status::default();
        loop {
            match self.receive()? {
                FromService::Progress(progress) => on_progress(progress),
                FromService::Status(status) => now = status,
                FromService::Reply(reply) => return Ok((*reply, now)),
                FromService::Hello { .. } | FromService::Matches(_) | FromService::Going { .. } => {
                }
            }
        }
    }

    /// Wait a few seconds for a service that is on its way back.
    fn reconnect(&mut self) -> std::io::Result<()> {
        let Client::Service { socket, cwd, .. } = self else {
            return Ok(());
        };
        let (socket, cwd) = (socket.clone(), cwd.clone());
        let mut last = std::io::Error::other("not connected");
        for _ in 0..50 {
            match Self::connect(&socket, cwd.clone()) {
                Ok((client, _)) => {
                    *self = client;
                    return Ok(());
                }
                Err(e) => last = e,
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(last)
    }

    fn send(&mut self, message: &ToService) -> std::io::Result<()> {
        let Client::Service { writer, .. } = self else {
            return Ok(());
        };
        let mut line = serde_json::to_string(message)?;
        line.push('\n');
        writer.write_all(line.as_bytes())
    }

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
