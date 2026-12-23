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
    STOP.load(Ordering::Relaxed)
}

/// A new request begins. Returns whether the last one was stopped.
pub fn carry_on() -> bool {
    STOP.swap(false, Ordering::Relaxed)
}

/// The real thing.
#[derive(Debug, Default, Clone, Copy)]
pub struct BashRunner;

/// Every `sudo` in a command becomes `sudo -A`, unless it must not ask.
const ASK_IN_A_WINDOW: &str = "() { case \"$1\" in \
    -n | -A | --non-interactive | --askpass) command sudo \"$@\" ;; \
    *) command sudo -A \"$@\" ;; esac; }";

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
            // The sudo of Ubuntu 26.04 only asks in a window when told to.
            bash.env("BASH_FUNC_sudo%%", ASK_IN_A_WINDOW);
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
        let stdout = collect(child.stdout.take());
        let stderr = collect(child.stderr.take());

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

fn collect<R: Read + Send + 'static>(pipe: Option<R>) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            let mut kept = 0;
            while let Ok(n) = pipe.read(&mut buffer) {
                if n == 0 {
                    break;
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
    fn sudo_asks_in_a_window() {
        // With a stand-in for sudo that says what it was given.
        let dir = tempfile::tempdir().unwrap();
        let sudo = dir.path().join("sudo");
        std::fs::write(&sudo, "#!/bin/sh\necho got \"$@\"\n").unwrap();
        let shell = |command: &str| {
            let out = Command::new("bash")
                .args(["-c", &format!("chmod +x sudo; PATH=.:$PATH; {command}")])
                .current_dir(dir.path())
                .env("BASH_FUNC_sudo%%", ASK_IN_A_WINDOW)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        assert_eq!(
            shell("sudo apt-get install -y x"),
            "got -A apt-get install -y x"
        );
        assert_eq!(shell("true && sudo -n true"), "got -n true");
        assert_eq!(shell("bash -c 'sudo id' | cat"), "got -A id");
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
