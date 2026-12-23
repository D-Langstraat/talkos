//! Listens on the user's own socket and hands each request to the assistant.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

use talkos_core::core::assistant::get_model::{Download, Going};
use talkos_core::core::assistant::matches::Matcher;
use talkos_core::core::assistant::setups::Setups;
use talkos_core::core::assistant::{Assistant, Session};
use talkos_core::core::desktop::apps;
use talkos_core::core::exec::runner;
use talkos_core::core::{paths, stores};

use crate::off_disk::{who_is, OffDisk};
use crate::protocol::{FromService, ToService};

/// Quiet work starts after this long without a request.
const QUIET_AFTER: Duration = Duration::from_secs(60);
/// How long the names of apps and files count as fresh.
const FRESH: Duration = Duration::from_secs(20);
/// How much of the conversation someone sees who comes back to it.
pub const SHOWN_BEFORE: usize = 30;
/// A line longer than this is not a person talking.
const MAX_LINE: u64 = 256 * 1024;

struct Shared {
    download: Arc<Download>,
    assistant: Mutex<Assistant>,
    /// Holds the words of a private chat in memory.
    off_disk: Mutex<OffDisk>,
    /// Not behind the assistant: typing goes on while it works.
    matcher: RwLock<Matcher>,
    /// Milliseconds from `started` to the last look around, plus one.
    looked: AtomicU64,
    started: Instant,
    /// Milliseconds from `started` to the last request.
    last_request: AtomicU64,
}

impl Shared {
    fn assistant(&self) -> MutexGuard<'_, Assistant> {
        // A panic in one request must not take the service down with it.
        self.assistant.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn keep_off_disk(&self, private: bool, who: Option<i32>) {
        let mut off_disk = self.off_disk.lock().unwrap_or_else(|e| e.into_inner());
        off_disk.set(private, who);
    }

    fn touch(&self) {
        let now = self.started.elapsed().as_millis() as u64;
        self.last_request.store(now, Ordering::Relaxed);
    }

    /// Read the names of apps and files again, unless that was just done.
    fn look_around(self: &Arc<Self>) {
        let now = self.started.elapsed().as_millis() as u64 + 1;
        let before = self.looked.load(Ordering::Relaxed);
        let fresh = before != 0 && now - before < FRESH.as_millis() as u64;
        let ours = !fresh
            && self
                .looked
                .compare_exchange(before, now, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok();
        if !ours {
            return;
        }
        let shared = Arc::clone(self);
        std::thread::spawn(move || {
            let setups = Setups::at(stores::at("setups.json"));
            let matcher = Matcher::look_around(apps::installed(), &paths::home_dir(), &setups);
            *shared.matcher.write().unwrap_or_else(|e| e.into_inner()) = matcher;
        });
    }

    fn quiet_for(&self) -> Duration {
        let last = Duration::from_millis(self.last_request.load(Ordering::Relaxed));
        self.started.elapsed().saturating_sub(last)
    }
}

/// Open the socket, taking over one left behind by a crash but never one that
/// is in use.
pub fn listen(path: &Path) -> std::io::Result<UnixListener> {
    if path.exists() {
        if UnixStream::connect(path).is_ok() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                "TalkOS is already running",
            ));
        }
        std::fs::remove_file(path)?;
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Serve until the process ends.
pub fn serve(listener: UnixListener, assistant: Assistant) {
    let shared = Arc::new(Shared {
        download: assistant.download(),
        assistant: Mutex::new(assistant),
        off_disk: Mutex::default(),
        matcher: RwLock::default(),
        looked: AtomicU64::new(0),
        started: Instant::now(),
        last_request: AtomicU64::new(0),
    });
    {
        let mut assistant = shared.assistant();
        assistant.carry_over_desktop();
        assistant.finish_leaving(true);
    }
    shared.look_around();
    let quiet = Arc::clone(&shared);
    std::thread::spawn(move || quiet_work(&quiet));
    let clock = Arc::clone(&shared);
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(5));
        let mut assistant = clock.assistant();
        assistant.do_what_is_due_now();
        assistant.finish_leaving(false);
    });
    for stream in listener.incoming().flatten() {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            // An error here means the other side went away.
            let _ = talk(&shared, stream);
        });
    }
}

fn quiet_work(shared: &Shared) {
    // Once soon after start, so the indexes are ready for the first question.
    std::thread::sleep(Duration::from_secs(5));
    let mut more = shared.assistant().quiet_work();
    loop {
        let pause = if more { 2 } else { 30 };
        std::thread::sleep(Duration::from_secs(pause));
        if shared.quiet_for() < QUIET_AFTER {
            more = true;
        } else if more {
            more = shared.assistant().quiet_work();
        }
    }
}

fn talk(shared: &Arc<Shared>, stream: UnixStream) -> std::io::Result<()> {
    let who = who_is(&stream);
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let mut session = Session::default();
    let mut send = |message: &FromService| -> std::io::Result<()> {
        let mut line = serde_json::to_string(message)?;
        line.push('\n');
        writer.write_all(line.as_bytes())
    };
    loop {
        let mut line = String::new();
        let read = std::io::Read::take(&mut reader, MAX_LINE).read_line(&mut line)?;
        if read == 0 || !line.ends_with('\n') {
            return Ok(());
        }
        let request: ToService = serde_json::from_str(&line)?;
        shared.touch();
        match request {
            ToService::Hello { cwd } => {
                session.cwd = cwd.filter(|folder| folder.is_dir());
                shared.look_around();
                let mut assistant = shared.assistant();
                assistant.look_at_the_clock();
                shared.keep_off_disk(assistant.status().private, who);
                send(&FromService::Hello {
                    greeting: assistant.greeting(),
                    suggestions: assistant.suggestions(),
                    so_far: assistant.so_far(SHOWN_BEFORE),
                    status: assistant.status(),
                    version: env!("CARGO_PKG_VERSION").to_string(),
                })?;
                assistant.get_ready();
            }
            // Without waiting for the assistant: it is busy, that is the point.
            ToService::Stop => runner::stop(),
            ToService::Going => {
                let job = runner::live().map(|live| Going {
                    text: live.line,
                    share: live.share,
                    over: false,
                });
                let download = shared.download.going();
                send(&FromService::Going { job, download })?;
            }
            ToService::Typing(text) => {
                let matcher = shared.matcher.read().unwrap_or_else(|e| e.into_inner());
                let matches = matcher.matches(&text);
                drop(matcher);
                send(&FromService::Matches(matches))?;
            }
            ToService::Saw(record) => shared.assistant().saw(record),
            ToService::Say(_) | ToService::Secret(_) => {
                let mut gone = false;
                let mut assistant = shared.assistant();
                let mut on_progress = |progress| {
                    gone |= gone || send(&FromService::Progress(progress)).is_err();
                };
                let reply = match &request {
                    ToService::Secret(secret) => {
                        assistant.handle_secret(&mut session, secret, &mut on_progress)
                    }
                    ToService::Say(text) => assistant.handle(&mut session, text, &mut on_progress),
                    _ => continue,
                };
                let status = assistant.status();
                shared.keep_off_disk(status.private, who);
                drop(assistant);
                shared.touch();
                send(&FromService::Status(status))?;
                send(&FromService::Reply(Box::new(reply)))?;
            }
        }
    }
}
