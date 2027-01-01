//! `talkos`: the Smart Terminal in any terminal.
//!
//! `talkos` alone starts a conversation; `talkos open firefox` says one thing.

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use talkos_core::t;

use talkos_core::core::assistant::brain::Source;
use talkos_core::core::assistant::{from_in_short, Progress, Reply};
use talkos_core::core::exec::answers::Question;
use talkos_core::core::exec::copies::Copies;
use talkos_core::core::exec::journal::{Journal, Record};
use talkos_core::core::exec::runner::{BashRunner, Outcome};
use talkos_core::core::keys::{wipe, Secret};
use talkos_core::core::lang;
use talkos_core::core::paths;
use talkos_core::core::settings::Settings;
use talkos_core::core::undo::{Hand, UndoLog};
use talkos_service::client::{Client, Now, Updated};
use talkos_service::setup::{bash_hook, Setup};
use talkos_service::terminal;
use talkos_service::{deleting, exporting};

const USAGE: &str = "\
talkos                  talk to your computer
talkos <what you want>  say one thing, like: talkos open my downloads
talkos --setup          bind the quick key (add --minimal for the clean screen)
talkos --bare on|off    hide or show the top bar, the dock and the icons at once
talkos --remove         put the desktop back the way it was
talkos --check          see what is working
talkos delete <boxes>   delete what it keeps, like: talkos delete chats web-lookups
talkos export [boxes]   a copy in a folder on your desktop, or one locked file with --locked
talkos --fresh          forget this computer's chats, facts and logs
talkos --terminal       a shell whose output TalkOS can see
talkos --shell-hook     print the Bash code that starts one in every terminal";

/// Why there is no answer, without the parts only a programmer can read.
fn lost(error: &std::io::Error) -> String {
    match Updated::is(error) {
        true => t!("talkos.type_exit_start_talkos_again_and", updated = Updated),
        false => t!("talkos.i_lost_the_connection_to_talkos", error = error),
    }
}

fn main() {
    lang::follow(&Settings::load().unwrap_or_default().language);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        [] => {
            stop_on_ctrl_c();
            bring_questions();
            converse()
        }
        ["--help" | "-h"] => {
            println!("{USAGE}");
            Ok(())
        }
        ["--version"] => {
            println!("talkos {}", talkos_core::core::this_version());
            Ok(())
        }
        ["--setup", rest @ ..] => setup(rest.contains(&"--minimal")),
        ["--bare", "on"] => desktop().minimal_look().map(|now| {
            if now {
                println!("{}", t!("talkos.everything_is_out_of_sight"));
            } else {
                println!("{}", t!("talkos.the_bar_goes_next"));
            }
        }),
        ["--bare", "off"] => desktop().usual_look(),
        ["--remove"] => desktop().remove(),
        ["--check"] => check(),
        ["delete", rest @ ..] if deleting::means_the_boxes(rest) => deleting::run(rest),
        ["export", rest @ ..] if exporting::means_the_boxes(rest) => exporting::run(rest),
        ["--fresh"] => fresh(),
        ["--terminal"] => std::process::exit(terminal::run(&paths::socket_path())),
        ["--shell-hook"] => {
            print!("{}", bash_hook());
            Ok(())
        }
        ["--failed", code, folder, command] => {
            note_failure(code, folder, command);
            Ok(())
        }
        [flag, ..] if flag.starts_with("--") => {
            Err(t!("talkos.i_dont_know", flag = flag, usage = USAGE))
        }
        _ => {
            stop_on_ctrl_c();
            bring_questions();
            say_once(&args.join(" "))
        }
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn desktop() -> Setup<'static> {
    Setup {
        runner: &BashRunner,
    }
}

fn open() -> Result<(Client, talkos_service::client::Welcome), String> {
    Client::open(&paths::socket_path(), std::env::current_dir().ok())
}

fn converse() -> Result<(), String> {
    let (mut client, welcome) = open()?;
    let screen = Screen::new();
    println!("{}", screen.bold(&welcome.greeting));
    println!(
        "{}",
        screen.dim(&t!(
            "talkos.mode_say_exit_to_leave",
            mode = welcome.status.mode
        ))
    );
    let input = std::io::stdin();
    loop {
        print!("{} ", screen.accent("›"));
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        match input.read_line(&mut line) {
            Ok(0) | Err(_) => return Ok(()),
            Ok(_) => {}
        }
        let text = line.trim();
        if matches!(
            text.to_lowercase().as_str(),
            "exit" | "quit" | "bye" | "goodbye"
        ) {
            return Ok(());
        }
        if !text.is_empty() {
            let mut reply = screen.converse(&mut client, text)?;
            while let Some(what) = &reply.secret {
                match hidden_line(what) {
                    Some(secret) => reply = screen.hand_over(&mut client, secret)?,
                    None => break,
                }
            }
        }
    }
}

static BUSY: AtomicBool = AtomicBool::new(false);

/// Ctrl+C stops what TalkOS is doing. When it isn't doing anything, it ends
/// this program as usual.
fn stop_on_ctrl_c() {
    // SAFETY: plain system calls on a set that lives on this stack. The signal
    // is blocked before any other thread starts, so only `sigwait` gets it.
    let set = unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGINT);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        set
    };
    std::thread::spawn(move || loop {
        let mut signal = 0;
        // SAFETY: as above.
        unsafe { libc::sigwait(&set, &mut signal) };
        if BUSY.load(Ordering::Relaxed) {
            Client::stop(&paths::socket_path());
        } else {
            println!();
            std::process::exit(130);
        }
    });
}

fn say_once(text: &str) -> Result<(), String> {
    let here = std::env::current_dir().ok();
    let mut client = Client::open_in_passing(&paths::socket_path(), here)?;
    let screen = Screen::new();
    let mut reply = screen.converse(&mut client, text)?;
    // One question may need one answer; without a person there, none is given.
    while reply.asks && std::io::stdin().is_terminal() {
        if let Some(secret) = reply.secret.as_deref().and_then(hidden_line) {
            reply = screen.hand_over(&mut client, secret)?;
            continue;
        }
        print!("{} ", screen.accent("›"));
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let answer = if line.trim().is_empty() {
            "no"
        } else {
            line.trim()
        };
        reply = screen.converse(&mut client, answer)?;
    }
    if reply.ok {
        Ok(())
    } else {
        std::process::exit(1);
    }
}

/// Read a line without showing it. Nothing typed means something else will be
/// said instead.
fn hidden_line(what: &str) -> Option<Secret> {
    if !std::io::stdin().is_terminal() {
        return None;
    }
    print!("{}", t!("talkos.type_it_unseen", what = what));
    let _ = std::io::stdout().flush();
    let quiet = NoEcho::on()?;
    let mut line = String::new();
    let read = std::io::stdin().read_line(&mut line);
    drop(quiet);
    println!();
    let secret = (read.is_ok() && !line.trim().is_empty()).then(|| Secret::new(line.trim()));
    wipe(&mut line);
    secret
}

/// What is typed doesn't show for as long as this lives.
struct NoEcho(libc::termios);

impl NoEcho {
    fn on() -> Option<Self> {
        // SAFETY: plain system calls on a struct that lives on this stack.
        unsafe {
            let mut now: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(libc::STDIN_FILENO, &mut now) != 0 {
                return None;
            }
            let before = now;
            now.c_lflag &= !libc::ECHO;
            (libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &now) == 0)
                .then_some(Self(before))
        }
    }
}

impl Drop for NoEcho {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &self.0) };
    }
}

/// While a command runs, it may ask something. The usual line to the service
/// waits for the end of it, so this has its own.
fn bring_questions() {
    std::thread::spawn(|| {
        let mut line = None;
        let mut now = move || {
            if line.is_none() {
                line = Client::for_typing(&paths::socket_path()).ok();
            }
            match line.as_mut().map(Client::going) {
                Some(Ok(now)) => now,
                _ => {
                    line = None;
                    Now::here()
                }
            }
        };
        loop {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if !BUSY.load(Ordering::Relaxed) {
                continue;
            }
            if let Some(question) = now().question {
                ask(&question, &mut now);
            }
        }
    });
}

fn ask(question: &Question, now: &mut dyn FnMut() -> Now) {
    let clear = if std::io::stdout().is_terminal() {
        "\r\x1b[K"
    } else {
        ""
    };
    if !std::io::stdin().is_terminal() {
        println!(
            "{clear}{}",
            t!("talkos.nobody_is_here", question = question.text)
        );
        Client::stop(&paths::socket_path());
        std::thread::sleep(std::time::Duration::from_secs(3));
        return;
    }
    let what = question.text.trim_end_matches(':');
    let hint = match question.hidden {
        true => t!("talkos.nothing_shows_while_you_type"),
        false => "",
    };
    print!("{clear}{what}{hint}: ");
    let _ = std::io::stdout().flush();
    let quiet = question.hidden.then(NoEcho::on).flatten();
    // Reading a line can't be called off, so it starts when there is one.
    let is_there = loop {
        let mut wait = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one struct on this stack, and its count.
        if unsafe { libc::poll(&mut wait, 1, 300) } > 0 {
            break true;
        }
        if now().question.is_none_or(|q| q.id != question.id) {
            break false;
        }
    };
    let mut line = String::new();
    if is_there && std::io::stdin().read_line(&mut line).is_ok() {
        let answer = Secret::new(line.trim_end_matches(['\n', '\r']));
        Client::answer(&paths::socket_path(), question.id, &answer);
    }
    wipe(&mut line);
    drop(quiet);
    if question.hidden || !is_there {
        println!();
    }
}

/// Prints replies, with color only when a person is looking.
struct Screen {
    color: bool,
}

impl Screen {
    fn new() -> Self {
        let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
        Self { color }
    }

    fn paint(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    fn bold(&self, text: &str) -> String {
        self.paint("1", text)
    }

    fn dim(&self, text: &str) -> String {
        self.paint("2", text)
    }

    fn accent(&self, text: &str) -> String {
        self.paint("36", text)
    }

    fn hand_over(&self, client: &mut Client, secret: Secret) -> Result<Reply, String> {
        let answer = client.secret(secret, &mut |_| {}).map_err(|e| lost(&e))?;
        self.show(&answer.0, "");
        Ok(answer.0)
    }

    fn converse(&self, client: &mut Client, text: &str) -> Result<Reply, String> {
        let mut streamed = String::new();
        let mut doing = false;
        let live = self.color;
        BUSY.store(true, Ordering::Relaxed);
        let answer = client
            .say(text, &mut |progress| {
                if !live {
                    return;
                }
                if doing {
                    print!("\r\x1b[K");
                    doing = false;
                }
                match progress {
                    Progress::Doing(what) if streamed.is_empty() => {
                        print!("{}", self.dim(&format!("{what}…")));
                        doing = true;
                    }
                    Progress::Doing(_) => {}
                    Progress::Text(piece) => {
                        print!("{piece}");
                        streamed.push_str(&piece);
                    }
                }
                let _ = std::io::stdout().flush();
            })
            .map_err(|e| lost(&e));
        BUSY.store(false, Ordering::Relaxed);
        let (reply, _) = answer?;
        if doing {
            print!("\r\x1b[K");
        }
        self.show(&reply, &streamed);
        Ok(reply)
    }

    fn show(&self, reply: &Reply, streamed: &str) {
        if streamed.trim() == reply.text.trim() && !streamed.is_empty() {
            println!();
        } else {
            if !streamed.is_empty() {
                println!();
            }
            println!("{}", reply.text);
        }
        if let Some(changed) = &reply.changed {
            println!("{changed}");
        }
        if let Some(credit) = &reply.credit {
            println!("{}", self.dim(credit));
        }
        if let Some(from) = from_in_short(&reply.from_where) {
            println!("{}", self.dim(&from));
        }
        for said in reply.talk.iter().flatten() {
            println!("You:  {}\nPaco: {}\n", said.asked, said.answer);
        }
        // There is no clipboard here, so the text itself is what helps.
        if let Some(copy) = &reply.copy {
            println!("{copy}");
        }
        for chat in &reply.chats {
            println!("  chat {:<5} {}  ({})", chat.id, chat.title, chat.when);
        }
        if let Some(details) = &reply.details {
            for line in details.lines() {
                println!("  {}", self.dim(line));
            }
        }
        for (i, choice) in reply.choices.iter().enumerate() {
            println!("  {} {}", self.accent(&format!("{}.", i + 1)), choice.label);
        }
        let mut footer = Vec::new();
        if !reply.evidence.is_empty() {
            footer.push(format!("from {}", reply.evidence.join(", ")));
        }
        if reply.source != Source::BuiltIn {
            let seconds = reply.took_ms as f64 / 1000.0;
            footer.push(format!("{} · {seconds:.1}s", reply.source.label()));
        }
        if !footer.is_empty() {
            println!("  {}", self.dim(&footer.join(" · ")));
        }
    }
}

fn setup(minimal: bool) -> Result<(), String> {
    let settings = Settings::load()?;
    if !Settings::path().exists() {
        settings.save()?;
    }
    let (done, failed) = Setup {
        runner: &BashRunner,
    }
    .install(&settings, minimal);
    for line in done {
        println!("✓ {line}");
    }
    for line in &failed {
        println!("✗ {line}");
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(t!("talkos.some_of_it_needs_a_gnome").to_string())
    }
}

/// Each part of TalkOS, and whether it is ready.
fn check() -> Result<(), String> {
    use std::os::unix::net::UnixStream;
    let settings = Settings::load()?;
    let show = |ok: bool, what: &str, note: &str| {
        println!(
            "{} {what}{}",
            if ok { "✓" } else { "✗" },
            if note.is_empty() {
                String::new()
            } else {
                format!(": {note}")
            }
        );
    };
    let running = UnixStream::connect(paths::socket_path()).is_ok();
    show(
        running,
        "service",
        if running {
            "running"
        } else {
            "not running; talkos works on its own meanwhile"
        },
    );

    let ollama = talkos_llm_ollama::OllamaClient::from_settings(&settings.local);
    match ollama.list_models() {
        Ok(models) => {
            show(true, "Ollama", "running");
            for wanted in [&settings.local.model, &settings.local.embedding_model] {
                let there = models
                    .iter()
                    .any(|m| m == wanted || m.starts_with(&format!("{wanted}:")));
                let note = if there {
                    "installed".to_string()
                } else {
                    format!("get it with: ollama pull {wanted}")
                };
                show(there, wanted, &note);
            }
        }
        Err(_) => show(
            false,
            "Ollama",
            "not running; everything but open conversation still works",
        ),
    }
    let cloud = talkos_llm_cloud::CloudClient::from_settings(
        &settings.cloud,
        talkos_core::core::keys::cloud_key(),
    );
    show(true, "mode", &settings.ai.mode.to_string());
    show(
        true,
        "cloud",
        if cloud.is_some() {
            "set up"
        } else {
            "not set up, and not needed"
        },
    );
    let source = talkos_service::source_code();
    show(
        source.is_some(),
        "own source code",
        &source.map(|p| p.display().to_string()).unwrap_or_default(),
    );
    println!("  settings: {}", Settings::path().display());
    println!("  data:     {}", paths::data_dir().display());
    Ok(())
}

/// Start over, for a demo or a new owner. Desktop settings go back to how they
/// were; how TalkOS itself is set, and the models, stay.
fn fresh() -> Result<(), String> {
    let shown = |folder: std::path::PathBuf| folder.display().to_string();
    println!(
        "{}\n  {}",
        t!(
            "talkos.this_deletes_everything",
            folder = shown(paths::data_dir())
        ),
        talkos_core::core::stores::list().join("\n  ")
    );
    if !deleting::it_is_them() {
        return Err(t!("talkos.left_alone").to_string());
    }
    let service = |verb: &str| {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", verb, "talkosd.service"])
            .stderr(std::process::Stdio::null())
            .status();
    };
    service("stop");
    let hand = Hand {
        runner: &BashRunner,
        home: &paths::home_dir(),
        copies: &Copies::at(talkos_core::core::stores::at("copies")),
    };
    let changes = UndoLog::at(talkos_core::core::stores::at("undo.json"));
    if let Err(e) = hand.put_all_back(&changes) {
        println!("{}", t!("talkos.couldnt_put_back", e = e));
    }
    let cleared = talkos_core::core::stores::clear_all();
    service("start");
    cleared?;
    println!("{}", t!("talkos.all_clean"));
    Ok(())
}

fn note_failure(code: &str, folder: &str, command: &str) {
    let outcome = Outcome {
        exit_code: code.parse().ok(),
        ..Outcome::default()
    };
    let may = Settings::load().unwrap_or_default().terminal.watch;
    if !may || command.split_whitespace().next() == Some("talkos") {
        return;
    }
    let folder = PathBuf::from(folder);
    let record = Record::new(command.trim(), &folder, &outcome);
    Journal::default().append(&record.in_a_terminal());
}
