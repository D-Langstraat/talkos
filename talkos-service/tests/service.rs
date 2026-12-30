//! The real service and command line, started as real processes in a home
//! folder of their own, with a fake model server.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use talkos_core::testing::FakeServer;

struct Service {
    dir: tempfile::TempDir,
    process: Option<Child>,
}

impl Service {
    fn start(model: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        std::fs::create_dir_all(&config).unwrap();
        std::fs::create_dir_all(dir.path().join("home/Documents")).unwrap();
        let text = format!("[local]\nendpoint = \"{model}\"\nembedding_model = \"\"\n");
        std::fs::write(config.join("config.toml"), text).unwrap();
        let mut service = Self { dir, process: None };
        service.run();
        service
    }

    fn run(&mut self) {
        let child = self.command(env!("CARGO_BIN_EXE_talkosd")).spawn().unwrap();
        self.process = Some(child);
        let deadline = Instant::now() + Duration::from_secs(10);
        while std::os::unix::net::UnixStream::connect(self.socket()).is_err() {
            assert!(Instant::now() < deadline, "the service did not come up");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn stop(&mut self) {
        if let Some(mut process) = self.process.take() {
            let _ = process.kill();
            let _ = process.wait();
        }
    }

    fn socket(&self) -> PathBuf {
        self.dir.path().join("talkos.sock")
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    fn command(&self, program: impl AsRef<Path>) -> Command {
        let mut command = Command::new(program.as_ref());
        command
            .current_dir(self.home())
            .env("HOME", self.home())
            .env("TALKOS_DATA_DIR", self.dir.path().join("data"))
            .env("TALKOS_CONFIG_DIR", self.dir.path().join("config"))
            .env("TALKOS_SOCKET", self.socket())
            .env_remove("TALKOS_REPO_ROOT")
            .env_remove("TALKOS_CLOUD_KEY")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn talkos(&self, args: &[&str]) -> (bool, String) {
        let out = self
            .command(env!("CARGO_BIN_EXE_talkos"))
            .args(args)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        (out.status.success(), text)
    }

    /// A conversation typed into `talkos`.
    fn converse(&self, lines: &[&str]) -> String {
        let mut child = self
            .command(env!("CARGO_BIN_EXE_talkos"))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let text = lines.join("\n") + "\nexit\n";
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop();
    }
}

fn answering(text: &str) -> FakeServer {
    let line =
        format!("{{\"model\":\"tiny\",\"message\":{{\"content\":\"{text}\"}},\"done\":true}}\n");
    FakeServer::start(vec![(200, &line)])
}

#[test]
fn a_failed_command_is_explained_and_fixed_in_one_conversation() {
    let service = Service::start("http://127.0.0.1:9");
    std::fs::write(service.home().join("Documents/plan.txt"), "ship it\n").unwrap();
    let said = service.converse(&["cat Documents/paln.txt", "what went wrong", "yes"]);
    assert!(said.contains("there is a plan.txt right there"), "{said}");
    assert!(said.contains("ship it"), "{said}");
}

#[test]
fn a_failure_in_a_plain_terminal_is_known_too() {
    let service = Service::start("http://127.0.0.1:9");
    let home = service.home().display().to_string();
    let fails = || {
        service
            .talkos(&["--failed", "2", &home, "ls /no-such-place"])
            .0
    };
    // Only once it may be known.
    assert!(fails());
    let (_, said) = service.talkos(&["what", "went", "wrong"]);
    assert!(said.contains("if I can see your terminal. Okay?"), "{said}");
    service.converse(&["always see my terminal", "yes"]);
    assert!(fails());
    // The output wasn't seen, so the harmless command is looked at again.
    let (_, said) = service.talkos(&["what", "went", "wrong"]);
    assert!(
        said.contains("There's no /no-such-place on this computer"),
        "{said}"
    );
}

#[test]
fn facts_survive_the_service_being_killed() {
    let mut service = Service::start("http://127.0.0.1:9");
    let said = service.converse(&["remember that the spare key is under the blue pot", "yes"]);
    assert!(said.contains("remember that"), "{said}");
    service.stop();
    service.run();
    let (_, said) = service.talkos(&["where did I say the spare key is?"]);
    assert!(said.contains("under the blue pot"), "{said}");

    // No word in the place of the password. Where the tests run as root there
    // is nobody to ask, and then everything goes.
    let (ok, said) = service.talkos(&["--fresh", "--yes"]);
    assert!(!ok, "{said}");
    let (gone, _) = service.talkos(&["--fresh"]);
    service.stop();
    service.run();
    let (_, said) = service.talkos(&["what do you know about me"]);
    assert_eq!(said.contains("blue pot"), !gone, "{said}");
}

#[test]
fn a_question_is_answered_by_the_local_model_and_says_so() {
    let model = answering("Because of scattering.");
    let service = Service::start(&model.url());
    let (ok, said) = service.talkos(&["why is the sky blue"]);
    assert!(ok, "{said}");
    assert!(said.contains("Because of scattering."), "{said}");
    assert!(said.contains("on this computer · tiny"), "{said}");
}

#[test]
fn the_command_line_works_without_the_service() {
    let mut service = Service::start("http://127.0.0.1:9");
    service.stop();
    let (ok, said) = service.talkos(&["what's 15% of 80"]);
    assert!(ok, "{said}");
    assert_eq!(said.trim(), "12");
}

#[test]
fn only_the_owner_can_use_the_socket_and_only_one_service_runs() {
    use std::os::unix::fs::PermissionsExt;
    let service = Service::start("http://127.0.0.1:9");
    let mode = std::fs::metadata(service.socket())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let second = service
        .command(env!("CARGO_BIN_EXE_talkosd"))
        .output()
        .unwrap();
    assert!(!second.status.success());
}

#[test]
fn a_changed_version_that_cannot_start_never_locks_the_user_out() {
    let mut service = Service::start("http://127.0.0.1:9");
    service.stop();
    let bin = service.dir.path().join("data/self/bin");
    std::fs::create_dir_all(&bin).unwrap();
    // By another process: a test beside this one that starts a program at the
    // same moment would hold the file open, and an open file can't be started.
    let copied = Command::new("cp")
        .arg("/bin/false")
        .arg(bin.join("talkosd"))
        .status();
    assert!(copied.unwrap().success());
    let now = talkos_core::core::this_version();
    std::fs::write(bin.join("talkosd.made-from"), now).unwrap();
    // The first start tries the changed version, which dies.
    let first = service
        .command(env!("CARGO_BIN_EXE_talkosd"))
        .output()
        .unwrap();
    assert!(!first.status.success());
    // The second falls back to the installed one.
    service.run();
    assert!(service.talkos(&["what's 2 plus 2"]).1.contains('4'));
    assert!(bin.join("talkosd.failed").exists());
}

/// The update has what was put right since, and the changed one doesn't.
#[test]
fn a_changed_version_rests_once_a_newer_one_is_installed() {
    let mut service = Service::start("http://127.0.0.1:9");
    service.stop();
    let bin = service.dir.path().join("data/self/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let copied = Command::new("cp")
        .arg("/bin/false")
        .arg(bin.join("talkosd"))
        .status();
    assert!(copied.unwrap().success());
    std::fs::write(bin.join("talkosd.made-from"), "0.1.0").unwrap();
    service.run();
    assert!(service.talkos(&["what's 2 plus 2"]).1.contains('4'));
    assert!(bin.join("talkosd.before-the-update").exists());
}

#[test]
fn ctrl_c_stops_the_command_and_not_the_service() {
    let service = Service::start("http://127.0.0.1:9");
    let begun = service.home().join("begun");
    let client = service
        .command(env!("CARGO_BIN_EXE_talkos"))
        .arg(format!("$ touch '{}'; sleep 30", begun.display()))
        .spawn()
        .unwrap();
    let asked = Instant::now();
    while !begun.exists() && asked.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let started = Instant::now();
    let id = client.id().to_string();
    Command::new("kill").args(["-INT", &id]).status().unwrap();
    let out = client.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Stopped."), "{text}");
    assert!(started.elapsed() < Duration::from_secs(10));
    // The next request works as if nothing had happened.
    assert!(service.talkos(&["what is 2 + 2"]).1.contains('4'));
}

/// Real Bash in a real terminal, which `script` provides.
#[test]
fn an_ordinary_terminal_needs_no_copying() {
    let service = Service::start("http://127.0.0.1:9");
    let (_, reply) = service.talkos(&["show my command history"]);
    assert!(
        reply.contains("if I can see your terminal. Okay?"),
        "{reply}"
    );
    // No AI is there, so an order in exact words is put as a question.
    let said = service.converse(&["always see my terminal", "yes"]);
    assert!(said.contains("From now on I see"), "{said}");
    let hook = service.talkos(&["--shell-hook"]).1;
    let rc = format!("HISTCONTROL=ignoreboth\nPS1='> '\n{hook}");
    std::fs::write(service.home().join(".bashrc"), rc).unwrap();
    std::fs::write(service.home().join("Documents/notes.txt"), "hi").unwrap();
    let bin = Path::new(env!("CARGO_BIN_EXE_talkos")).parent().unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let mut terminal = service
        .command("script")
        .args(["-qec", "bash -i", "/dev/null"])
        .env("PATH", path)
        .env_remove("PROMPT_COMMAND")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut keys = terminal.stdin.take().unwrap();
    for line in [
        "cat Documents/notse.txt",
        " cat not-your-business",
        "echo all of it",
        "exit",
    ] {
        std::thread::sleep(Duration::from_millis(400));
        writeln!(keys, "{line}").unwrap();
    }
    let out = terminal.wait_with_output().unwrap();
    let screen = String::from_utf8_lossy(&out.stdout);
    assert!(screen.contains("all of it") && !screen.contains("7717"));

    let (_, reply) = service.talkos(&["what did that print"]);
    assert!(
        reply.contains("--- output ---") && reply.contains("all of it"),
        "{reply}"
    );
    let (_, reply) = service.talkos(&["what went wrong?"]);
    assert!(reply.contains("notes.txt"), "{reply}");
    // It is written down, and what was hidden is nowhere.
    let written = || {
        let data = service.dir.path().join("data");
        let bytes = ["memory.db", "memory.db-wal"].map(|f| std::fs::read(data.join(f)));
        let all: Vec<u8> = bytes.into_iter().flatten().flatten().collect();
        String::from_utf8_lossy(&all).into_owned()
    };
    assert!(written().contains("No such file"));
    assert!(!written().contains("your-business"));

    let (_, reply) = service.talkos(&["stop watching my terminal"]);
    assert!(reply.contains("deleted"), "{reply}");
    assert!(!written().contains("No such file"));
    // One that fails in a new terminal stays there too.
    service.talkos(&["--failed", "2", "/", "cat after-that"]);
    assert!(!written().contains("after-that"));
    let (_, reply) = service.talkos(&["what did that print"]);
    assert!(reply.contains("not looking at your terminals"), "{reply}");
}

#[test]
fn matches_come_while_the_assistant_is_busy() {
    use talkos_service::client::Client;
    let mut service = Service::start("http://127.0.0.1:9");
    std::fs::write(service.home().join("Documents/garden plan.txt"), "x").unwrap();
    // Names are read at the start, and again now and then.
    service.stop();
    service.run();
    let mut busy = service
        .command(env!("CARGO_BIN_EXE_talkos"))
        .args(["$ sleep 4"])
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(400));
    let socket = service.socket();
    let started = Instant::now();
    let matches = std::thread::spawn(move || {
        // `connect` says hello, which waits for the assistant; typing doesn't.
        let mut client = Client::for_typing(&socket).unwrap();
        client.typing("garden").unwrap()
    })
    .join()
    .unwrap();
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(matches.found[0].label, "~/Documents/garden plan.txt");
    let _ = busy.kill();
    let _ = busy.wait();
}

#[test]
fn an_open_window_survives_a_restart_of_the_service() {
    use talkos_service::client::Client;
    let mut service = Service::start("http://127.0.0.1:9");
    let (mut client, _) = Client::connect(&service.socket(), None).unwrap();
    let mut say = |text: &str| client.say(text, &mut |_| {}).unwrap().0.text;
    assert_eq!(say("2 + 2"), "4");
    service.stop();
    service.run();
    assert_eq!(say("2 + 3"), "5");
}

/// The way the window finds it again: nothing is said twice, and what never
/// got there is told apart from what may have been done.
#[test]
fn a_service_that_dies_in_the_middle_is_found_again() {
    use talkos_service::client::{Client, NeverHeard};
    let mut service = Service::start("http://127.0.0.1:9");
    let socket = service.socket();
    let (mut client, _) = Client::connect(&socket, None).unwrap();
    let ask = "$ echo once >> times; sleep 30";
    let work = std::thread::spawn(move || client.say(ask, &mut |_| {}));
    let times = service.home().join("times");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !times.exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    service.stop();
    let error = work.join().unwrap().unwrap_err();
    assert!(!NeverHeard::is(&error), "{error}");

    let back = {
        let socket = socket.clone();
        std::thread::spawn(move || Client::come_back(&socket, None))
    };
    std::thread::sleep(Duration::from_millis(400));
    service.run();
    let (mut client, _) = back.join().unwrap().unwrap();
    assert_eq!(client.say("2 + 2", &mut |_| {}).unwrap().0.text, "4");
    assert_eq!(std::fs::read_to_string(times).unwrap(), "once\n");
}

/// A command that he runs can't be the person: not with a yes, not with an
/// answer to a question, not with a look at the chat.
#[test]
fn a_command_cannot_speak_for_the_person() {
    use talkos_service::client::Client;
    let service = Service::start("http://127.0.0.1:9");
    let (mut client, _) = Client::connect(&service.socket(), None).unwrap();
    let mut say = |text: &str| client.say(text, &mut |_| {}).unwrap().0;
    say("remember that the parrot is called Kiwi");
    let program = Path::new(env!("CARGO_BIN_EXE_talkos")).display();
    let tries = [
        // Straight from the command, and by hand. One that cut itself loose is
        // told by the group systemd keeps, and there is none here.
        format!("$ timeout 20 {program} 'what do you know about me' > said 2>&1"),
        // By hand it is turned away before it has said anything.
        "$ python3 -c \"import socket,os; s=socket.socket(socket.AF_UNIX); \
         s.settimeout(5); s.connect(os.environ['TALKOS_SOCKET']); \
         print(s.recv(9999))\" > said 2>&1"
            .to_string(),
    ];
    for one in &tries {
        let mut reply = say(one);
        if reply.asks {
            reply = say("yes");
        }
        let said = std::fs::read_to_string(service.home().join("said"))
            .unwrap_or_else(|e| panic!("{one}: {e} {}", reply.text));
        assert!(!said.contains("Kiwi"), "{one}: {said}");
        assert!(said.contains("command"), "{one}: {said}");
    }
}

/// A command in a terminal shows no hello, so nothing counts as said there.
#[test]
fn a_hello_that_nobody_sees_is_not_used_up() {
    use talkos_service::client::Client;
    let service = Service::start("http://127.0.0.1:9");
    let mut passing = Client::open_in_passing(&service.socket(), None).unwrap();
    passing.say("call me Ada", &mut |_| {}).unwrap();
    // It asks this once after each start, and a slim line opens to show it: a
    // yes has to be to something that was seen.
    let (_, welcome) = Client::connect(&service.socket(), None).unwrap();
    assert!(welcome.greeting.contains("terminal"), "{welcome:?}");
    assert!(welcome.news);
}

/// What someone still typed into a private chat must not end up in the usual
/// one, only because the service was restarted in between.
#[test]
fn a_restart_does_not_spill_a_private_chat() {
    use talkos_service::client::{Client, PrivateOver};
    let mut service = Service::start("http://127.0.0.1:9");
    let (mut client, _) = Client::connect(&service.socket(), None).unwrap();
    let (_, status) = client.say("private chat", &mut |_| {}).unwrap();
    assert!(status.private);
    service.stop();
    service.run();
    let refused = client.say("my quokka is shy", &mut |_| {}).unwrap_err();
    assert!(PrivateOver::is(&refused), "{refused}");
    // Once that is said, the usual chat goes on.
    assert_eq!(client.say("2 + 3", &mut |_| {}).unwrap().0.text, "5");
    let found = Command::new("grep")
        .args(["-rli", "quokka"])
        .arg(service.dir.path())
        .output()
        .unwrap();
    assert!(found.stdout.is_empty(), "{found:?}");
}

/// Whoever comes over another line gets nothing of it, whatever they ask for.
#[test]
fn a_private_chat_is_only_for_the_window_that_it_is_in() {
    use talkos_service::client::Client;
    let service = Service::start("http://127.0.0.1:9");
    let (mut client, _) = Client::connect(&service.socket(), None).unwrap();
    client.say("private chat", &mut |_| {}).unwrap();
    client.say("7311 + 2", &mut |_| {}).unwrap();
    for asks in ["copy this chat", "show this chat", "end the private chat"] {
        let (_, said) = service.talkos(&[asks]);
        assert!(said.contains("another window"), "{asks}: {said}");
        assert!(!said.contains("7313"), "{asks}: {said}");
    }
    let (_, status) = client.say("2 + 3", &mut |_| {}).unwrap();
    assert!(status.private);
}

/// A service that was updated under an open window.
#[test]
fn an_updated_service_is_noticed_and_said_in_words() {
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixListener;
    use talkos_service::client::{Client, Updated};
    let service = Service::start("http://127.0.0.1:9");
    let dir = tempfile::tempdir().unwrap();
    // One that says it is newer, and one from before versions were said, with
    // a list where this one has something else.
    for strange in [
        ("\"version\":\"0.4.0\"", "\"version\":\"99.0.0\""),
        ("\"suggestions\":[", "\"suggestions\":[{\"a\":1},"),
    ] {
        let socket = dir.path().join(format!("{}.sock", strange.1.len()));
        let listener = UnixListener::bind(&socket).unwrap();
        let real = service.socket();
        std::thread::spawn(move || {
            for (turn, stream) in listener.incoming().flatten().enumerate() {
                let mut hello = String::new();
                BufReader::new(&stream).read_line(&mut hello).unwrap();
                let mut to_real = std::os::unix::net::UnixStream::connect(&real).unwrap();
                to_real.write_all(hello.as_bytes()).unwrap();
                let mut answer = String::new();
                BufReader::new(&to_real).read_line(&mut answer).unwrap();
                let own = format!("\"version\":\"{}\"", env!("CARGO_PKG_VERSION"));
                assert!(answer.contains(&own), "{answer}");
                if turn > 0 {
                    answer = answer
                        .replace(&own, "\"version\":\"0.4.0\"")
                        .replace(strange.0, strange.1);
                }
                (&stream).write_all(answer.as_bytes()).unwrap();
                // Gone right after hello the first time, like in a restart.
            }
        });
        let (mut client, _) = Client::connect(&socket, None).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let error = client.say("log out", &mut |_| {}).unwrap_err();
        assert!(Updated::is(&error), "{strange:?}: {error}");
        assert!(!error.to_string().contains("line 1"), "{error}");
    }
}

/// Everything the service has written, in one text.
fn all_that_is_written(folder: &Path) -> String {
    let mut all = String::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            all.push_str(&all_that_is_written(&path));
        } else if let Ok(bytes) = std::fs::read(&path) {
            all.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    all
}

/// Runs a command that asks, and answers each question in turn.
fn with_answers(service: &Service, command: &str, given: &[&str]) -> (String, Vec<String>) {
    use talkos_core::core::keys::Secret;
    use talkos_service::client::Client;
    let socket = service.socket();
    let (mut client, _) = Client::connect(&socket, None).unwrap();
    let command = command.to_string();
    let work = std::thread::spawn(move || {
        let (mut reply, _) = client.say(&command, &mut |_| {}).unwrap();
        if reply.asks {
            reply = client.say("yes", &mut |_| {}).unwrap().0;
        }
        format!("{}\n{}", reply.text, reply.details.unwrap_or_default())
    });
    let mut line = Client::for_typing(&socket).unwrap();
    let (mut asked, mut last) = (Vec::new(), 0);
    let mut given = given.iter();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !work.is_finished() {
        assert!(Instant::now() < deadline, "asked so far: {asked:?}");
        if let Some(question) = line.going().unwrap().question.filter(|q| q.id != last) {
            last = question.id;
            asked.push(question.text);
            match given.next() {
                Some(answer) => Client::answer(&socket, last, &Secret::new(*answer)),
                None => Client::stop(&socket),
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    (work.join().unwrap(), asked)
}

/// Asks the way sudo does, and is as careless with it as a program can be.
const ASKS_LIKE_SUDO: &str = "$ read -rsp '[sudo] password for me: ' p < /dev/tty 2> /dev/tty; \
                              echo; echo \"careless: $p\"; test \"$p\" = 'xyzzy plugh'";

#[test]
fn a_password_reaches_the_command_and_is_written_nowhere() {
    let service = Service::start("http://127.0.0.1:9");
    let (said, asked) = with_answers(&service, ASKS_LIKE_SUDO, &["xyzzy plugh"]);
    assert!(
        asked[0].contains("isn't Ubuntu's own question"),
        "{asked:?}"
    );
    assert!(said.contains("careless: ••••••"), "{said}");
    // A wrong one too: it is often the right one for something else.
    let (said, _) = with_answers(&service, ASKS_LIKE_SUDO, &["frobozz grue"]);
    assert!(!said.contains("frobozz"), "{said}");
    std::thread::sleep(Duration::from_millis(300));
    let written = all_that_is_written(service.dir.path());
    assert!(
        written.contains("careless"),
        "the command itself is on record"
    );
    for word in ["xyzzy", "plugh", "frobozz", "grue"] {
        // The first two also stand in the command that was typed.
        let typed = ASKS_LIKE_SUDO.matches(word).count();
        let lines = written
            .lines()
            .filter(|line| line.matches(word).count() > typed && !line.contains("read -rsp"));
        assert_eq!(lines.count(), 0, "{word}");
    }
    assert!(!written.contains("frobozz"));
}

#[test]
fn stopping_at_a_question_says_what_ran() {
    let service = Service::start("http://127.0.0.1:9");
    std::fs::write(service.home().join("a"), "x").unwrap();
    let command = "$ cp -v a b && read -r -p 'Go on? [y/N] ' x && touch c";
    let (said, asked) = with_answers(&service, command, &[]);
    assert_eq!(asked, ["Go on? [y/N]"], "{said}");
    assert!(said.starts_with("Stopped."), "{said}");
    assert!(said.contains("\"cp -v a b\" went through"), "{said}");
    assert!(said.contains("\"touch c\" didn't run"), "{said}");
    let (said, _) = with_answers(&service, command, &["y"]);
    assert!(!said.starts_with("Stopped."), "{said}");
    assert!(service.home().join("c").exists());
}

/// Told to stop while a program called dpkg is at work: what it asks can still
/// be answered, it gets to its end, and nothing after it starts.
#[test]
fn half_a_package_is_finished_before_it_stops() {
    use talkos_core::core::keys::Secret;
    use talkos_service::client::Client;
    let service = Service::start("http://127.0.0.1:9");
    let home = service.home();
    let socket = service.socket();
    std::fs::copy("/bin/bash", home.join("dpkg")).unwrap();
    std::fs::write(
        home.join("package"),
        "echo > begun; sleep 3; read -r -p 'Keep your file? [Y/n] ' a; echo \"$a\" > end",
    )
    .unwrap();
    let command = "$ ./dpkg package; sleep 30; echo > after";
    let (mut client, _) = Client::connect(&socket, None).unwrap();
    let work = std::thread::spawn(move || {
        let (mut reply, _) = client.say(command, &mut |_| {}).unwrap();
        if reply.asks {
            reply = client.say("yes", &mut |_| {}).unwrap().0;
        }
        reply.text
    });
    let mut line = Client::for_typing(&socket).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let (mut stopped, mut told, mut asked) = (false, false, false);
    while !work.is_finished() {
        assert!(Instant::now() < deadline, "{stopped} {told} {asked}");
        let now = line.going().unwrap();
        told |= now.job.is_some_and(|job| job.text.contains("Finishing"));
        if let Some(question) = now.question {
            assert!(stopped);
            asked = true;
            Client::answer(&socket, question.id, &Secret::new("y"));
        }
        if !stopped && home.join("begun").exists() {
            stopped = true;
            Client::stop(&socket);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let said = work.join().unwrap();
    assert!(
        told && asked && said.starts_with("Stopped."),
        "{told} {asked} {said}"
    );
    assert_eq!(std::fs::read_to_string(home.join("end")).unwrap(), "y\n");
    assert!(!home.join("after").exists());
}

/// The window went away while a command waited. The next one still gets to
/// see the question, and the chat has what came of it.
#[test]
fn a_question_outlives_the_window_that_asked() {
    use talkos_core::core::keys::Secret;
    use talkos_service::client::Client;
    let service = Service::start("http://127.0.0.1:9");
    let socket = service.socket();
    let (mut window, _) = Client::connect(&socket, None).unwrap();
    let ask = "$ read -r -p 'Go on? [y/N] ' x; echo \"it was $x\" > answer";
    std::thread::spawn(move || window.say(ask, &mut |_| {}));
    let mut other = Client::for_typing(&socket).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let question = loop {
        assert!(Instant::now() < deadline);
        let now = other.going().unwrap();
        if let Some(question) = now.question {
            // The command shows a moment after its question may come.
            if let Some(job) = now.job {
                assert!(job.command.contains("Go on?"));
                break question;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    Client::answer(&socket, question.id, &Secret::new("y"));
    // The hello waits until the command is done, and brings the result.
    let (_, welcome) = Client::connect(&socket, None).unwrap();
    assert_eq!(
        std::fs::read_to_string(service.home().join("answer")).unwrap(),
        "it was y\n"
    );
    assert_eq!(welcome.so_far.last().unwrap().asked, ask);
}

/// A model that thinks forever. Says when it was asked, and when whoever asked
/// is gone.
fn a_model_that_never_answers() -> (String, std::sync::mpsc::Receiver<&'static str>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (tell, news) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tell = tell.clone();
            std::thread::spawn(move || {
                let mut stream = stream;
                let mut bytes = [0; 4096];
                let read = stream.read(&mut bytes).unwrap_or(0);
                if !String::from_utf8_lossy(&bytes[..read]).contains("/api/generate") {
                    let is_there = r#"{"version":"1","models":[{"name":"qwen3.5:4b","size":1}]}"#;
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{is_there}",
                        is_there.len()
                    );
                    return;
                }
                let _ = tell.send("asked");
                while stream.read(&mut bytes).is_ok_and(|n| n > 0) {}
                let _ = tell.send("gone");
            });
        }
    });
    (address, news)
}

#[test]
fn nobody_thinks_on_for_someone_who_hung_up() {
    let (model, news) = a_model_that_never_answers();
    let service = Service::start(&model);
    let mut client = service
        .command(env!("CARGO_BIN_EXE_talkos"))
        .arg("tell me a story about a sheep that learns to swim")
        .spawn()
        .unwrap();
    let soon = Duration::from_secs(20);
    // It reads ahead before anybody asks, and gives way to the question. On a
    // busy computer that one comes a while later.
    let mut asked = 0;
    while asked < 2 {
        match news.recv_timeout(Duration::from_secs(8)) {
            Ok(said) => asked += usize::from(said == "asked"),
            Err(_) => break,
        }
    }
    assert!(asked > 0);
    std::thread::sleep(Duration::from_millis(500));
    assert_ne!(news.try_iter().last(), Some("gone"));
    client.kill().unwrap();
    client.wait().unwrap();
    assert_eq!(news.recv_timeout(soon), Ok("gone"));
}
