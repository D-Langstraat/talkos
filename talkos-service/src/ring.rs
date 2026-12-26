//! Makes a sound when a timer is over, and shows a message with buttons, until
//! someone stops it. This runs beside the assistant, because an answer that
//! takes a while must not make a timer late.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Local;
use talkos_core::core::assistant::schedule::notification;
use talkos_core::core::assistant::timer::{says_it_is_over, says_it_was_missed};
use talkos_core::core::exec::runner::{self, BashRunner, Runner};
use talkos_core::core::timers::{Event, State, Timer, Timers};
use talkos_core::t;

const SOUNDS: &[&str] = &[
    "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga",
    "/usr/share/sounds/freedesktop/stereo/complete.oga",
];
const PLAYERS: &[&str] = &["pw-play", "paplay"];
/// Between one time and the next, so that it can be talked over.
const PAUSE: Duration = Duration::from_millis(700);

/// The sound, again and again.
#[derive(Default)]
struct Sound {
    now: Option<Child>,
    ended: Option<std::time::Instant>,
}

impl Sound {
    fn go_on(&mut self) {
        if let Some(child) = &mut self.now {
            if matches!(child.try_wait(), Ok(None)) {
                return;
            }
            self.now = None;
            self.ended = Some(std::time::Instant::now());
        }
        if self.ended.is_some_and(|ended| ended.elapsed() < PAUSE) {
            return;
        }
        let Some(sound) = SOUNDS.iter().find(|s| Path::new(s).exists()) else {
            return;
        };
        self.now = PLAYERS.iter().find_map(|player| {
            Command::new(player)
                .arg(sound)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        });
        self.ended = Some(std::time::Instant::now());
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.now.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.ended = None;
    }
}

/// The message on the desktop about one of them. Its number, once it is there.
type Number = Arc<Mutex<Option<String>>>;

fn show(timers: &Timers, timer: &Timer) -> Number {
    let number = Number::default();
    let (kept, timers, timer) = (Arc::clone(&number), timers.clone(), timer.clone());
    std::thread::spawn(move || {
        let mut command = Command::new("notify-send");
        command
            .args(["--urgency=critical", "--app-name=TalkOS", "--icon=talkos"])
            .arg("--print-id")
            .arg(format!("--action=stop={}", t!("timer.stop")))
            .arg(format!("--action=more={}", t!("timer.five_more")))
            .args(["--", "Paco", &says_it_is_over(&timer)])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let Ok(mut child) = command.spawn() else {
            notify(&says_it_is_over(&timer));
            return;
        };
        let mut pressed = String::new();
        if let Some(out) = child.stdout.take() {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if line.chars().all(|c| c.is_ascii_digit()) {
                    *kept.lock().unwrap_or_else(|e| e.into_inner()) = Some(line);
                } else {
                    pressed = line;
                }
            }
        }
        let shown = child.wait().is_ok_and(|status| status.success());
        let mine = |timers: &Timers| {
            let mut all = timers.all().into_iter();
            all.any(|t| t.id == timer.id && t.state == State::Rings)
        };
        if !shown {
            notify(&says_it_is_over(&timer));
        } else if mine(&timers) {
            match pressed.as_str() {
                "more" => timers.change(timer.id, |t| {
                    t.add(chrono::Duration::minutes(5), Local::now())
                }),
                // Closed is heard.
                _ => timers.stop(timer.id),
            };
        }
    });
    number
}

fn close(number: &Number) {
    let number = number.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(number) = number {
        run(&format!(
            "gdbus call --session --timeout 3 --dest org.freedesktop.Notifications \
             --object-path /org/freedesktop/Notifications \
             --method org.freedesktop.Notifications.CloseNotification {number}"
        ));
    }
}

fn notify(text: &str) {
    run(&notification(text, true));
}

fn run(command: &str) {
    BashRunner.run(command, Path::new("/"), Duration::from_secs(10));
}

pub fn ring(timers: &Timers, counts_to_24: impl Fn() -> bool) {
    runner::on_my_own();
    let mut sound = Sound::default();
    let mut shown: HashMap<i64, Number> = HashMap::new();
    loop {
        let now = Local::now();
        for event in timers.look(now) {
            if let Event::Missed(timer) = event {
                notify(&says_it_was_missed(&timer, counts_to_24()));
            }
        }
        let all = timers.all();
        let ringing: Vec<&Timer> = all.iter().filter(|t| t.state == State::Rings).collect();
        for timer in &ringing {
            shown.entry(timer.id).or_insert_with(|| show(timers, timer));
        }
        shown.retain(|id, number| {
            let rings = ringing.iter().any(|t| t.id == *id);
            if !rings {
                close(number);
            }
            rings
        });
        match ringing.is_empty() {
            true => sound.stop(),
            false => sound.go_on(),
        }
        // On the second, without looking more often than that needs.
        let soon = all
            .iter()
            .filter(|t| t.state == State::Runs)
            .filter_map(|t| t.ends())
            .map(|ends| (ends - Local::now()).num_milliseconds().max(0))
            .min()
            .unwrap_or(1000);
        let wait = if ringing.is_empty() { 1000 } else { 150 };
        let wait = soon.clamp(20, wait);
        std::thread::sleep(Duration::from_millis(wait.unsigned_abs()));
    }
}
