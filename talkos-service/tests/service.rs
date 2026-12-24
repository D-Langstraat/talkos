//! The real service and command line, started as real processes in a home
//! folder of their own, with a fake model server.

use std::io::Write;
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
    let (ok, _) = service.talkos(&["--failed", "2", &home, "ls /no-such-place"]);
    assert!(ok);
    // The output wasn't seen, so the harmless command is looked at again.
    let (_, said) = service.talkos(&["what", "went", "wrong"]);
    assert!(said.contains("/no-such-place doesn't exist"), "{said}");
}

#[test]
fn facts_survive_the_service_being_killed() {
    let mut service = Service::start("http://127.0.0.1:9");
    let (_, said) = service.talkos(&["remember that the spare key is under the blue pot"]);
    assert!(said.contains("remember that"), "{said}");
    service.stop();
    service.run();
    let (_, said) = service.talkos(&["where did I say the spare key is?"]);
    assert!(said.contains("under the blue pot"), "{said}");

    let (ok, _) = service.talkos(&["--fresh", "--yes"]);
    assert!(ok);
    service.stop();
    service.run();
    let (_, said) = service.talkos(&["what do you know about me"]);
    assert!(!said.contains("blue pot"), "{said}");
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

#[test]
fn ctrl_c_stops_the_command_and_not_the_service() {
    let service = Service::start("http://127.0.0.1:9");
    let started = Instant::now();
    let client = service
        .command(env!("CARGO_BIN_EXE_talkos"))
        .args(["$ sleep 30"])
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(700));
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
    // Only the failure is on disk, and what was hidden is nowhere.
    let written = std::fs::read_to_string(service.dir.path().join("data/logs/exec.jsonl")).unwrap();
    assert!(written.contains("No such file") && !written.contains("all of it"));
    assert!(!written.contains("your-business"));

    service.talkos(&["stop watching my terminal"]);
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
