//! Listens on the user's own socket and hands each request to the assistant.

use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};
use talkos_core::core::assistant::reply::Reply;
use talkos_core::t;

use talkos_core::core::assistant::commands::this_time_is_over;
use talkos_core::core::assistant::conversation::{read_meaning, Quiet};
use talkos_core::core::assistant::earlier;
use talkos_core::core::assistant::get_model::Download;
use talkos_core::core::assistant::matches::Matcher;
use talkos_core::core::assistant::schedule::notification;
use talkos_core::core::assistant::self_test;
use talkos_core::core::assistant::setups::Setups;
use talkos_core::core::assistant::{menu, while_it_runs, window as context_window};
use talkos_core::core::assistant::{Assistant, Session};
use talkos_core::core::day_by_day::{watch::Watch, Area};
use talkos_core::core::desktop::apps;
use talkos_core::core::exec::answers;
use talkos_core::core::exec::journal::Journal;
use talkos_core::core::exec::one_job;
use talkos_core::core::exec::right_name::clear_leftovers;
use talkos_core::core::exec::runner::{self, BashRunner, Runner};
use talkos_core::core::keys::wipe;
use talkos_core::core::system_record::SystemRecord;
use talkos_core::core::text::shorten;
use talkos_core::core::timers::{State, Timers};
use talkos_core::core::{paths, stores};

use crate::client::Now;
use crate::closes;
use crate::corner::Corner;
use crate::exporting::desktop;
use crate::off_disk::OffDisk;
use crate::on_air::Air;
use crate::protocol::{FromService, OnTimer, ToService};
use crate::ring::ring;
use crate::who::Caller;

const FIRST_AFTER: Duration = Duration::from_secs(5);

/// Between two pieces of work, and between two looks at the house.
const SOON: Duration = Duration::from_secs(2);
const NOW_AND_THEN: Duration = Duration::from_secs(30);

/// Quiet work starts after this long without a request.
const QUIET_AFTER: Duration = Duration::from_secs(60);
/// So long after an answer a chat that is nearly full gets told in short, while
/// they still read. Not at once: when they go on in the middle of it, the model
/// on this computer has to read a part of the chat again.
const READS_THE_ANSWER: Duration = Duration::from_secs(8);
/// What they just said is learned sooner, so that it is quick the next time.
const A_MOMENT: Duration = Duration::from_secs(6);
/// And so long, that nobody is there.
const AWAY_AFTER: Duration = Duration::from_secs(5 * 60);
/// How long the names of apps and files count as fresh.
const FRESH: Duration = Duration::from_secs(20);
/// How much of the conversation someone sees who comes back to it.
pub const SHOWN_BEFORE: usize = 2_000;
/// A line longer than this is not a person talking.
const MAX_LINE: u64 = 256 * 1024;

struct Shared {
    download: Arc<Download>,
    assistant: Mutex<Assistant>,
    /// What was asked while something ran, until that is over.
    asides: Mutex<Vec<(String, Reply)>>,
    /// Holds the words of a private chat in memory.
    off_disk: Mutex<OffDisk>,
    /// The window that a private chat is in.
    private_with: Mutex<Option<i32>>,
    /// Not behind the assistant: typing goes on while it works.
    matcher: RwLock<Matcher>,
    /// Not behind it either, because time doesn't wait for an answer.
    timers: Timers,
    /// What plays without a window in sight.
    air: Air,
    corner: Corner,
    /// Milliseconds from `started` to the last look around, plus one.
    looked: AtomicU64,
    started: Instant,
    /// Milliseconds from `started` to the last request.
    last_request: AtomicU64,
    /// How often somebody said something.
    said: AtomicU64,
}

impl Shared {
    fn assistant(&self) -> MutexGuard<'_, Assistant> {
        // A panic in one request must not take the service down with it.
        self.assistant.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The one that turned a private chat on, or came first while it was.
    fn may_see(&self, private: bool, who: Option<i32>) -> bool {
        let with = self.private_with.lock().unwrap_or_else(|e| e.into_inner());
        !private || with.is_some() && *with == who
    }

    fn keep_off_disk(&self, private: bool, who: Option<i32>) {
        {
            let mut with = self.private_with.lock().unwrap_or_else(|e| e.into_inner());
            *with = match private {
                // Closed and opened again, it is another program and the same person.
                true => with
                    .filter(|pid| Path::new(&format!("/proc/{pid}")).exists())
                    .or(who),
                false => None,
            };
        }
        let mut off_disk = self.off_disk.lock().unwrap_or_else(|e| e.into_inner());
        off_disk.set(private, who);
    }

    fn touch(&self) {
        let now = self.started.elapsed().as_millis() as u64;
        self.last_request.store(now, Ordering::Relaxed);
        runner::someone_came();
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
                t!("service.already_running"),
            ));
        }
        std::fs::remove_file(path)?;
    }
    // SAFETY: only changes which rights new files of this process get.
    let before = unsafe { libc::umask(0o177) };
    let listener = UnixListener::bind(path);
    // SAFETY: as above.
    unsafe { libc::umask(before) };
    let listener = listener?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Serve until the process ends.
pub fn serve(listener: UnixListener, assistant: Assistant) {
    this_time_is_over();
    clear_leftovers();
    assistant.note_the_version();
    let shared = Arc::new(Shared {
        timers: assistant.kept_timers(),
        air: Air::default(),
        corner: Corner::default(),
        download: assistant.download(),
        assistant: Mutex::new(assistant),
        asides: Mutex::default(),
        off_disk: Mutex::default(),
        private_with: Mutex::default(),
        matcher: RwLock::default(),
        looked: AtomicU64::new(0),
        started: Instant::now(),
        last_request: AtomicU64::new(0),
        said: AtomicU64::new(0),
    });
    {
        let mut assistant = shared.assistant();
        assistant.carry_over_desktop();
        assistant.finds_its_place();
        assistant.finish_leaving(true);
        assistant.own_up_to_what_was_cut_off();
        assistant.pick_up_to_dos();
    }
    shared.look_around();
    let quiet = Arc::clone(&shared);
    std::thread::spawn(move || quiet_work(&quiet));
    let clock = Arc::clone(&shared);
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(5));
        clock.assistant().greet_a_sign_in();
        // One at a time, and whoever waits for an answer comes between.
        while clock.assistant().open_the_next().is_some() {
            std::thread::sleep(Duration::from_millis(300));
        }
        let mut assistant = clock.assistant();
        assistant.do_what_is_due_now();
        assistant.finish_leaving(false);
    });
    let rings = Arc::clone(&shared);
    std::thread::spawn(move || {
        ring(&rings.timers, || {
            let assistant = rings.assistant.try_lock();
            assistant.is_ok_and(|a| a.status().counts_to_24)
        });
    });
    let listens = Arc::clone(&shared);
    std::thread::spawn(move || listens.air.watch());
    let looks = Arc::clone(&shared);
    std::thread::spawn(move || looks.corner.watch());
    // None of these may wait for the assistant, which may be what waits.
    one_job::is_watched_by(closes::looks_out);
    std::thread::spawn(point_out_questions);
    std::thread::spawn(note_what_is_busy);
    std::thread::spawn(note_changed_settings);
    let update = Arc::clone(&shared);
    std::thread::spawn(move || become_the_new_version(&update));
    for stream in listener.incoming().flatten() {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            // An error here means the other side went away.
            let _ = talk(&shared, stream);
        });
    }
}

fn quiet_work(shared: &Shared) {
    // A model without a graphics card takes a minute for what every question
    // begins with, so it begins before anybody asks.
    shared.assistant().get_ready();
    // Once soon after start, so the indexes are ready for the first question.
    std::thread::sleep(FIRST_AFTER);
    let mut more = true;
    if shared.last_request.load(Ordering::Relaxed) == 0 {
        more = one_piece(shared);
    }
    let mut upkeep = Instant::now();
    let mut written_down_after = 0;
    let record = SystemRecord::open_default(&paths::home_dir());
    loop {
        // A test needs the model to itself, or its times say nothing.
        let here = shared.quiet_for() < QUIET_AFTER || self_test::is_working();
        if here {
            more = true;
            let reads = || shared.quiet_for() >= READS_THE_ANSWER;
            if reads() && !self_test::is_working() {
                // An answer that was still on its way is there now, and they
                // have only just begun to read it.
                let mut assistant = shared.assistant();
                let request = shared.last_request.load(Ordering::Relaxed);
                // Once after each request, also when nobody could write it.
                if reads() && request != written_down_after {
                    written_down_after = request;
                    if assistant.has_a_chat_to_write_down() {
                        runner::quietly(|| assistant.write_down_the_chat());
                    }
                }
            }
        } else if more {
            more = one_piece(shared);
        } else if shared.quiet_for() > AWAY_AFTER {
            // One at a time, so that whoever comes back doesn't wait.
            runner::quietly(|| shared.assistant().do_one_while_away());
            // Without holding on to the assistant.
            let back = || shared.quiet_for() < QUIET_AFTER;
            let _ = record.look_once_a_day(&ask_quietly, &back);
        }
        // Also when someone is back, so that it ends. That is the only thing
        // that can't wait, and someone who is here shouldn't notice the rest.
        let ends_soon = shared.assistant().is_keeping_house();
        if upkeep.elapsed() >= if ends_soon { SOON } else { NOW_AND_THEN } {
            runner::quietly(|| shared.assistant().keep_house());
            runner::quietly(|| shared.assistant().back_up_when_its_time());
            upkeep = Instant::now();
        }
        let ends_soon = shared.assistant().is_keeping_house();
        std::thread::sleep(match ends_soon || more && !here {
            true => SOON,
            false if here => A_MOMENT,
            false => NOW_AND_THEN,
        });
    }
}

/// One piece of work for later. What takes long is done without holding on to
/// the assistant.
fn one_piece(shared: &Shared) -> bool {
    runner::quietly(|| {
        let next = shared.assistant().begin_quiet_work();
        match next {
            Quiet::Meaning(model) => {
                let read = read_meaning(model.as_ref());
                shared.assistant().end_quiet_work(read)
            }
            Quiet::More(more) => more,
        }
    })
}

fn notify(text: &str) {
    // The key that opens the window is how to get there.
    let command = notification(text, false);
    BashRunner.run(&command, Path::new("/"), Duration::from_secs(10));
}

/// So that "why was it so slow this morning?" has an answer.
fn note_what_is_busy() {
    let record = SystemRecord::open_default(&paths::home_dir());
    let mut before = record.look_at_work();
    loop {
        std::thread::sleep(Duration::from_secs(60));
        let now = record.look_at_work();
        // Without a place to write there is nothing to say about it either.
        let _ = record.note_busy(&before, &now);
        before = now;
    }
}

/// A look at the computer that nobody sees.
fn ask_quietly(command: &str) -> Option<String> {
    let said = BashRunner.run(command, Path::new("/"), Duration::from_secs(20));
    said.success().then_some(said.stdout)
}

/// So that "what changed before it broke?" knows the moment. The rest of that
/// record is written once a day.
fn note_changed_settings() {
    let record = SystemRecord::open_default(&paths::home_dir());
    loop {
        // The folder comes with the first setting that somebody changes.
        let watch = Watch::on(&paths::home_dir().join(".config/dconf"));
        while watch.as_ref().is_ok_and(|watch| watch.wait().is_ok()) {
            if record.known(Area::Settings).is_some() {
                let _ = record.settings_changed_now(&ask_quietly);
            }
        }
        std::thread::sleep(Duration::from_secs(600));
    }
}

/// A command may wait for an answer while no window is open that shows it.
fn point_out_questions() {
    runner::on_my_own();
    let mut pointed_out = 0;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let Some((question, unseen)) = answers::unseen_for() else {
            continue;
        };
        if question.id == pointed_out || unseen < Duration::from_secs(4) {
            continue;
        }
        pointed_out = question.id;
        notify(match question.password {
            true => t!("service.i_need_your_password"),
            false => t!("service.something_asks"),
        });
    }
}

/// An update puts a new program in this one's place. Starting it right away
/// would cut off whatever is going on, and that may be the update itself. So
/// this waits for a quiet moment.
fn become_the_new_version(shared: &Shared) {
    let is_replaced = || {
        std::fs::read_link("/proc/self/exe")
            .is_ok_and(|me| me == Path::new("/usr/bin/talkosd (deleted)"))
    };
    loop {
        std::thread::sleep(Duration::from_secs(2));
        if !is_replaced() || shared.quiet_for() < Duration::from_secs(3) || runner::is_running() {
            continue;
        }
        // Still putting things in their places.
        if Path::new("/usr/bin/talkosd").metadata().is_err() || package_is_changing() {
            continue;
        }
        {
            let Ok(assistant) = shared.assistant.try_lock() else {
                continue;
            };
            // It lives in the memory of this process.
            if assistant.status().private {
                continue;
            }
        }
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "--no-block", "restart", "talkosd.service"])
            .status();
        std::thread::sleep(Duration::from_secs(30));
    }
}

fn package_is_changing() -> bool {
    let Ok(all) = std::fs::read_dir("/proc") else {
        return false;
    };
    all.flatten().any(|entry| {
        std::fs::read_to_string(entry.path().join("comm")).is_ok_and(|name| name.trim() == "dpkg")
    })
}

/// Waits until whoever is on the other end hangs up, or until the work is
/// over. A command that runs goes on, because half an update helps nobody.
/// What is only thought about has nobody left to hear it.
fn watch_for_a_hang_up(line: &UnixStream, over: Arc<AtomicBool>) {
    let Ok(line) = line.try_clone() else {
        return;
    };
    let watch = move || {
        while !over.load(Ordering::Relaxed) {
            let mut one = libc::pollfd {
                fd: line.as_raw_fd(),
                events: libc::POLLRDHUP,
                revents: 0,
            };
            // SAFETY: one descriptor that `line` keeps open.
            let news = unsafe { libc::poll(&mut one, 1, 500) };
            let gone = one.revents & (libc::POLLRDHUP | libc::POLLHUP) != 0;
            if news > 0 && gone && !over.load(Ordering::Relaxed) {
                if Now::here().job.is_none() {
                    runner::stop();
                }
                return;
            }
        }
    };
    let watching = std::thread::Builder::new().name("hang-up".into());
    let _ = watching.spawn(watch);
}

/// Over when it goes out of sight, also when the work ends in a panic.
struct UntilOver(Arc<AtomicBool>);

impl Drop for UntilOver {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn talk(shared: &Arc<Shared>, stream: UnixStream) -> std::io::Result<()> {
    let caller = Caller::of(&stream);
    // Whatever a command of his says here, it isn't the person.
    if caller.is_none_or(Caller::comes_from_a_command) {
        let mut line = serde_json::to_string(&FromService::Reply(Box::new(Reply::sorry(t!(
            "service.not_from_a_command"
        )))))?;
        line.push('\n');
        return (&stream).write_all(line.as_bytes());
    }
    let is_ours = caller.is_some_and(Caller::is_ours);
    let who = caller.map(|caller| caller.pid);
    let line_out = stream.try_clone()?;
    // From a terminal, for one sentence. The window comes back for its answer.
    let mut for_one = false;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let mut session = Session::default();
    // While somebody looks for a command that ran.
    let mut ran_before = None;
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
        if !request.is_only_a_look() {
            shared.touch();
        }
        // What must not be seen stays nowhere it was read into.
        if matches!(request, ToService::Answer { .. } | ToService::Secret(_)) {
            wipe(&mut line);
        }
        match request {
            ToService::Hello { cwd, in_passing } => {
                for_one = in_passing;
                session = Session::in_folder(cwd.filter(|folder| folder.is_dir()));
                session.is_a_window = is_ours && !in_passing;
                session.is_from_elsewhere = !caller.is_some_and(Caller::is_the_window);
                shared.look_around();
                let mut assistant = shared.assistant();
                assistant.look_at_the_clock();
                shared.keep_off_disk(assistant.status().private, who);
                let (greeting, news, more) = match in_passing {
                    true => {
                        assistant.hello_in_passing();
                        (String::new(), false, false)
                    }
                    false => assistant.hello_at_once(),
                };
                let status = assistant.status_in(&session);
                send(&FromService::Hello {
                    greeting,
                    news,
                    more: more && is_ours,
                    suggestions: assistant.suggestions(),
                    // A private chat is only for the window that it is in.
                    so_far: match is_ours && shared.may_see(status.private, who) {
                        true => assistant.so_far(SHOWN_BEFORE),
                        false => Vec::new(),
                    },
                    status,
                    version: env!("CARGO_PKG_VERSION").to_string(),
                })?;
                assistant.get_ready();
                assistant.sweep_pictures();
            }
            // Said once, so it goes to the window or stays for later.
            ToService::ByTheWay => {
                let before = shared.said.load(Ordering::Relaxed);
                let nobody = || shared.said.load(Ordering::Relaxed) == before;
                let mut says = None;
                if is_ours {
                    let ahead = shared.assistant().looks_ahead();
                    let seen = ahead.look();
                    let assistant = shared.assistant();
                    if nobody() {
                        let more = assistant.by_the_way(seen);
                        says = more.map(|more| (more, assistant.suggestions()));
                    }
                }
                send(&FromService::ByTheWay(says))?;
            }
            // Without waiting for the assistant: it is busy, that is the point.
            ToService::Stop => runner::stop(),
            ToService::Going => {
                let now = Now::here();
                send(&FromService::Going {
                    job: now.job,
                    download: shared.download.going(),
                    question: now.question.filter(|_| is_ours).map(Box::new),
                    timers: shared.timers.all(),
                    on_air: shared.air.on(),
                    beside: shared.corner.now(),
                    open_for: one_job::open_for(),
                })?;
            }
            ToService::Timer(id, what) => {
                let now = chrono::Local::now();
                shared.timers.change(id, |timer| match what {
                    OnTimer::Pause => timer.pause(now),
                    OnTimer::GoOn => timer.go_on(now),
                    OnTimer::More => timer.add(chrono::Duration::minutes(1), now),
                    OnTimer::Stop => timer.state = State::Over,
                });
            }
            ToService::Player(what) => shared.air.press(what),
            // Whoever it is: to close something harms nobody.
            ToService::LockNow => one_job::close_all(),
            // Only what shows a question can bring its answer.
            ToService::Answer { id, text } => {
                if is_ours {
                    answers::answer(id, &text);
                }
            }
            ToService::Typing(text) => {
                let matcher = shared.matcher.read().unwrap_or_else(|e| e.into_inner());
                let matches = matcher.matches(&text);
                drop(matcher);
                send(&FromService::Matches(matches))?;
            }
            // What ran is nobody's business but theirs.
            ToService::Earlier(text, counts_to_24) => {
                // Not again for every letter.
                let is_old = |(read, _): &(Instant, _)| read.elapsed() > Duration::from_secs(2);
                if is_ours && ran_before.as_ref().is_none_or(is_old) {
                    ran_before = Some((Instant::now(), Journal::default().read()));
                }
                let ran = ran_before.as_ref().map_or(&[][..], |(_, ran)| ran);
                let found = earlier::find(&text, ran, chrono::Local::now(), counts_to_24);
                send(&FromService::Matches(found))?;
            }
            // Without waiting for the assistant, and for nobody but them. What
            // was read in a private chat was never kept.
            ToService::WhatHeRead(id) => {
                let rounds = match is_ours {
                    true => context_window::of_an_answer(id),
                    false => Vec::new(),
                };
                send(&FromService::WhatHeRead(rounds))?;
            }
            ToService::SaveWhatHeRead(id) => {
                let saved = match is_ours {
                    true => context_window::save(id, &desktop()),
                    false => Err(t!("service.not_from_a_command").to_string()),
                };
                let saved = saved.map(|path| paths::friendly(&path));
                send(&FromService::Saved(saved))?;
            }
            ToService::Saw(record) => shared.assistant().saw(record),
            ToService::HadTheWindow(record) => {
                if is_ours {
                    shared.assistant().had_the_window(&record);
                }
            }
            ToService::Menu => {
                let menu = shared.assistant().menu();
                send(&FromService::Menu(menu))?;
            }
            // Without waiting either: it is about what runs right now, which is
            // no use once that is over.
            ToService::Aside(text) => {
                let page = || is_ours.then(|| menu::opens_meanwhile(&text)).flatten();
                let answer = while_it_runs::answer(&text).or_else(page).map(Box::new);
                if let (Some(reply), Ok(mut asides)) = (&answer, shared.asides.lock()) {
                    // A page that opened is no part of the chat.
                    if reply.menu.is_none() {
                        asides.push((text, (**reply).clone()));
                    }
                }
                send(&FromService::Aside(answer))?;
            }
            ToService::Say(_)
            | ToService::Again(_)
            | ToService::Here(_)
            | ToService::With(..)
            | ToService::Secret(_)
            | ToService::Pick(_)
            | ToService::Press(_)
            | ToService::AskThere(..) => {
                let mut gone = false;
                runner::a_request_came();
                shared.said.fetch_add(1, Ordering::Relaxed);
                let over = UntilOver(Arc::default());
                if for_one {
                    watch_for_a_hang_up(&line_out, over.0.clone());
                }
                let mut assistant = shared.assistant();
                let mut on_progress = |progress| {
                    gone |= gone || send(&FromService::Progress(progress)).is_err();
                };
                // What is said there is for one window, and "copy this chat"
                // from another one would give it all away.
                let private = assistant.status().private;
                let elsewhere = private && !shared.may_see(true, who);
                let reply = match &request {
                    _ if elsewhere => Reply::sorry(t!("private_chat.is_elsewhere")),
                    ToService::Secret(secret) => {
                        assistant.handle_secret(&mut session, secret, &mut on_progress)
                    }
                    ToService::Say(text) => assistant.handle(&mut session, text, &mut on_progress),
                    ToService::Again(text) => {
                        assistant.run_again(&mut session, text, &mut on_progress)
                    }
                    ToService::Here(files) => assistant.is_here(&mut session, files),
                    ToService::With(pictures, text) => {
                        assistant.handle_with(&mut session, pictures, text, &mut on_progress)
                    }
                    ToService::Pick(say) => {
                        assistant.picked_in_the_menu(&mut session, say, &mut on_progress)
                    }
                    ToService::Press(say) => {
                        assistant.pressed_in_the_menu(&mut session, say, &mut on_progress)
                    }
                    ToService::AskThere(here, text) => {
                        assistant.asked_in_the_menu(&mut session, here, text, &mut on_progress)
                    }
                    _ => continue,
                };
                drop(over);
                let asides = shared
                    .asides
                    .lock()
                    .map(|mut all| std::mem::take(&mut *all));
                for (asked, reply) in asides.unwrap_or_default() {
                    assistant.said_aside(&asked, &reply);
                }
                let status = assistant.status_in(&session);
                shared.keep_off_disk(status.private, who);
                drop(assistant);
                shared.touch();
                let quiet = status.private || reply.step_aside;
                let text = shorten(&reply.text, 160);
                // "Done." alone doesn't say what is done.
                let text = match &request {
                    ToService::Say(said)
                    | ToService::Again(said)
                    | ToService::Pick(said)
                    | ToService::Press(said)
                        if text.len() < 12 =>
                    {
                        format!("{text} {}", shorten(said, 100))
                    }
                    _ => text,
                };
                let sent = send(&FromService::Status(status))
                    .and_then(|()| send(&FromService::Reply(Box::new(reply))));
                // The window closed in the meantime, maybe because of what
                // was asked. The answer is in the chat, and this says so.
                if sent.is_err() && !quiet {
                    notify(&text);
                }
                sent?;
            }
        }
    }
}
