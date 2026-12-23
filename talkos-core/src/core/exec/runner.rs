//! Runs one Bash command line and reports exactly what happened.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Output beyond this is dropped, so a runaway command cannot fill memory.
const OUTPUT_LIMIT: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outcome {
    /// `None` when the command was killed or never started.
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub duration_ms: u64,
}

impl Outcome {
    pub fn success(&self) -> bool {
        self.exit_code == Some(0)
    }
}

/// Runs commands. The assistant only knows this trait, so tests exercise
/// shutdowns and deletions without any of them happening.
pub trait Runner: Send + Sync {
    fn run(&self, command: &str, cwd: &Path, timeout: Duration) -> Outcome;
}

static STOP: AtomicBool = AtomicBool::new(false);

/// Stop what is running for the user, from any thread. It stays stopped until
/// [`carry_on`], so the next step of a job doesn't start either.
pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
}

pub fn stopping() -> bool {
    !ON_MY_OWN.get() && STOP.load(Ordering::Relaxed)
}

thread_local! {
    static ON_MY_OWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// This thread works in the background, so stopping what the user is waiting
/// for leaves it alone.
pub fn on_my_own() {
    ON_MY_OWN.set(true);
}

/// A new request begins. Returns whether the last one was stopped.
pub fn carry_on() -> bool {
    STOP.swap(false, Ordering::Relaxed)
}

/// What the command that the user waits for is printing right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Live {
    /// Its last line.
    pub line: String,
    /// From 0 to 1, when that line has a percentage in it.
    pub share: Option<f32>,
}

static LIVE: Mutex<Option<(Instant, Live)>> = Mutex::new(None);

/// `None` when nothing runs, or only since a moment ago.
pub fn live() -> Option<Live> {
    let live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    live.as_ref()
        .filter(|(since, _)| since.elapsed() > Duration::from_millis(600))
        .map(|(_, live)| live.clone())
}

fn set_live(live: Option<(Instant, Live)>) {
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = live;
}

/// Read what just came in. Programs draw a bar by starting the same line over
/// and over, so the newest piece of the line is what counts.
fn look_at(piece: &[u8]) {
    let text = String::from_utf8_lossy(piece);
    let Some(line) = text
        .split(['\n', '\r'])
        .rev()
        .map(without_colors)
        .find(|line| !line.trim().is_empty())
    else {
        return;
    };
    let share = percentage(&line);
    let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, live)) = live.as_mut() {
        live.share = share;
        live.line = line.trim().chars().take(120).collect();
    }
}

fn without_colors(line: &str) -> String {
    let mut out = String::new();
    let mut letters = line.chars();
    while let Some(c) = letters.next() {
        if c == '\u{1b}' {
            // Up to the letter that ends the sequence.
            for c in letters.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if !c.is_control() || c == '\t' {
            out.push(c);
        }
    }
    out
}

/// The last "42%" or "42.5 %" in a line.
fn percentage(line: &str) -> Option<f32> {
    let before = line[..line.rfind('%')?].trim_end();
    let start = before
        .rfind(|c: char| !c.is_ascii_digit() && c != '.')
        .map_or(0, |i| {
            i + before[i..].chars().next().map_or(1, char::len_utf8)
        });
    let number: f32 = before[start..].parse().ok()?;
    (0.0..=100.0).contains(&number).then_some(number / 100.0)
}

/// The real thing.
#[derive(Debug, Default, Clone, Copy)]
pub struct BashRunner;

/// Holds a `sudo` that asks for the password in a window. It comes first on the
/// PATH, so scripts that a command starts find it too, whatever shell they use.
const OUR_SUDO: &str = "/usr/lib/talkos/bin";

impl Runner for BashRunner {
    fn run(&self, command: &str, cwd: &Path, timeout: Duration) -> Outcome {
        let started = Instant::now();
        let mut bash = Command::new("bash");
        bash.args(["--noprofile", "--norc", "-o", "pipefail", "-c", command])
            .current_dir(cwd)
            // Nobody is there to answer a prompt: fail instead of hanging.
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if std::env::var_os("SUDO_ASKPASS").is_some() {
            let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into());
            bash.env("PATH", format!("{OUR_SUDO}:{path}"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Its own process group, so a timeout reaches the whole pipeline.
            bash.process_group(0);
        }

        let mut child = match bash.spawn() {
            Ok(child) => child,
            Err(e) => {
                return Outcome {
                    stderr: format!("could not start bash: {e}"),
                    ..Outcome::default()
                }
            }
        };
        let watched = !ON_MY_OWN.get();
        if watched {
            set_live(Some((started, Live::default())));
        }
        let stdout = collect(child.stdout.take(), watched);
        let stderr = collect(child.stderr.take(), watched);

        let deadline = started + timeout;
        let mut pause = Duration::from_millis(2);
        let (exit_code, timed_out) = loop {
            match child.try_wait() {
                Ok(Some(status)) => break (status.code(), false),
                Ok(None) if Instant::now() >= deadline => {
                    kill_group(&mut child);
                    let _ = child.wait();
                    break (None, true);
                }
                Ok(None) if stopping() => {
                    kill_group(&mut child);
                    let _ = child.wait();
                    break (None, false);
                }
                Ok(None) => {
                    std::thread::sleep(pause);
                    pause = (pause * 2).min(Duration::from_millis(50));
                }
                Err(_) => break (None, false),
            }
        };

        if watched {
            set_live(None);
        }

        // Something the command left in the background may hold the pipes
        // open. Take what has arrived instead of waiting for it.
        let grace = Duration::from_millis(300);
        Outcome {
            exit_code,
            stdout: finish(stdout, grace),
            stderr: finish(stderr, grace),
            timed_out,
            duration_ms: started.elapsed().as_millis() as u64,
        }
    }
}

#[cfg(unix)]
fn kill_group(child: &mut std::process::Child) {
    // SAFETY: plain system call. The child was started as the leader of its
    // own group and has not been waited for, so the id still belongs to it.
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
}

#[cfg(not(unix))]
fn kill_group(child: &mut std::process::Child) {
    let _ = child.kill();
}

fn collect<R: Read + Send + 'static>(pipe: Option<R>, watched: bool) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            let mut kept = 0;
            while let Ok(n) = pipe.read(&mut buffer) {
                if n == 0 {
                    break;
                }
                if watched {
                    look_at(&buffer[..n]);
                }
                // Keep draining past the limit so the command is not blocked.
                let take = n.min(OUTPUT_LIMIT - kept);
                kept += take;
                if take > 0 && tx.send(buffer[..take].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    rx
}

fn finish(rx: mpsc::Receiver<Vec<u8>>, grace: Duration) -> String {
    let deadline = Instant::now() + grace;
    let mut bytes = Vec::new();
    while let Ok(part) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        bytes.extend(part);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Records commands instead of running them, for dry runs and tests.
#[derive(Default)]
pub struct DryRunner {
    ran: Mutex<Vec<(String, PathBuf)>>,
    replies: Mutex<Vec<(String, Outcome)>>,
}

impl DryRunner {
    /// Answer commands containing `needle` with `outcome`.
    pub fn reply(self, needle: &str, outcome: Outcome) -> Self {
        self.replies
            .lock()
            .unwrap()
            .push((needle.to_string(), outcome));
        self
    }

    pub fn commands(&self) -> Vec<String> {
        let ran = self.ran.lock().unwrap();
        ran.iter().map(|(command, _)| command.clone()).collect()
    }
}

impl Runner for DryRunner {
    fn run(&self, command: &str, cwd: &Path, _timeout: Duration) -> Outcome {
        self.ran
            .lock()
            .unwrap()
            .push((command.to_string(), cwd.to_path_buf()));
        let replies = self.replies.lock().unwrap();
        replies
            .iter()
            .find(|(needle, _)| command.contains(needle.as_str()))
            .map(|(_, outcome)| outcome.clone())
            .unwrap_or(Outcome {
                exit_code: Some(0),
                ..Outcome::default()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(command: &str, timeout_ms: u64) -> Outcome {
        BashRunner.run(command, Path::new("/"), Duration::from_millis(timeout_ms))
    }

    #[test]
    fn reads_how_far_a_program_is() {
        assert_eq!(percentage("######    42.5%"), Some(0.425));
        assert_eq!(
            percentage("pulling 81fb60c7daa8:  7% ▕█   ▏ 230 MB"),
            Some(0.07)
        );
        assert_eq!(percentage("é100%"), Some(1.0));
        assert_eq!(percentage("sure, 250%"), None);
        assert_eq!(percentage("no number %"), None);
        assert_eq!(without_colors("\u{1b}[1;32mok\u{1b}[0m"), "ok");
    }

    #[test]
    fn reports_output_and_exit_code() {
        let out = run("echo hi; echo oops >&2; exit 3", 5_000);
        assert_eq!(out.stdout, "hi\n");
        assert_eq!(out.stderr, "oops\n");
        assert_eq!(out.exit_code, Some(3));
        assert!(!out.success());
    }

    #[test]
    fn a_failure_inside_a_pipeline_counts() {
        assert!(!run("false | cat", 5_000).success());
    }

    #[test]
    fn input_is_closed_so_prompts_cannot_hang() {
        let out = run("read -r answer || echo none", 5_000);
        assert_eq!(out.stdout, "none\n");
    }

    #[test]
    fn a_timeout_kills_the_whole_pipeline() {
        let out = run("sleep 30 | sleep 30", 150);
        assert!(out.timed_out);
        assert_eq!(out.exit_code, None);
        assert!(out.duration_ms < 5_000);
    }

    #[test]
    fn a_background_process_does_not_hold_up_the_answer() {
        let out = run("sleep 5 & echo started", 4_000);
        assert_eq!(out.stdout, "started\n");
        assert!(out.duration_ms < 3_000);
    }

    #[test]
    fn output_is_capped() {
        let out = run("head -c 2000000 /dev/zero | tr '\\0' x", 10_000);
        assert!(out.success());
        assert_eq!(out.stdout.len(), OUTPUT_LIMIT);
    }
}
