//! What the secret files on this computer hold stays on this computer, however
//! somebody got at it: `grep -r`, `cat *`, a copy under another name, a packed
//! folder, an old chat.
//!
//! Nothing here looks at the command. At the door, the text on its way out is
//! compared with what stands in the files that hold secrets. That is only kept
//! in the memory of this program, as salted numbers, and never written down.

mod blank;
mod find;
mod values;

pub(super) use self::find::may_hold_one;
use self::find::Finder;
pub(super) use self::values::is_written_small as is_an_ordinary_word;
use crate::core::ai_router::{LlmChatMessage, LlmRequest};
use crate::core::paths;
use crate::t;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// So long a question may wait for a look at the folders.
const A_MOMENT: Duration = Duration::from_millis(8);
/// The very first one waits until all of them have been seen, or so long.
const THE_FIRST_TIME: Duration = Duration::from_millis(1500);

/// Stands where a value stood until the other filters are through, which would
/// take the words of [`in_words`] apart.
const GAP: &str = "\u{e0f1}";

static FINDER: Mutex<Option<Finder>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

fn finder() -> MutexGuard<'static, Option<Finder>> {
    let mut finder = FINDER.lock().unwrap_or_else(|e| e.into_inner());
    let home = paths::home_dir();
    if finder.as_ref().is_none_or(|f| f.home != home) {
        *finder = Some(Finder::new(&home));
    }
    finder
}

/// Look around in the background, a little at a time, so that a question
/// never waits for it.
pub fn get_ready() {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let looks = || {
        finder().iter_mut().for_each(Finder::look_at_the_files);
        loop {
            let mut finder = finder();
            let all = finder.as_mut().expect("it was just made");
            all.look_at_folders(A_MOMENT);
            if all.is_through() {
                break;
            }
            drop(finder);
            std::thread::sleep(A_MOMENT);
        }
        BUSY.store(false, Ordering::Release);
    };
    if std::thread::Builder::new().spawn(looks).is_err() {
        BUSY.store(false, Ordering::Release);
    }
}

/// Everything that is new since the last time, as far as a moment goes.
fn look_again(finder: &mut Finder, first: bool) {
    finder.look_at_the_files();
    // What was made a second ago is in a folder with a new date.
    finder.start_over();
    finder.look_at_folders(if first { THE_FIRST_TIME } else { A_MOMENT });
}

/// What it says where something was taken out.
pub(super) fn in_words(text: &str) -> String {
    text.replace(GAP, t!("gate.a_password"))
}

/// Blank what stays here in a question and in everything that goes along.
pub(super) fn keep(request: &mut LlmRequest) {
    let mut finder = finder();
    let finder = finder.as_mut().expect("it was just made");
    let first = !finder.is_through() && finder.round_never_ended();
    for message in request.messages.iter().flatten() {
        for call in &message.calls {
            in_each_text(&call.input, &mut |text| finder.follow(text));
        }
        names_of_files(&message.content, finder);
        if !finder.has_heard(&message.content) && comes_from_a_keeper(&message.content) {
            finder.learn_what_a_keeper_gave(&message.content);
        }
    }
    look_again(finder, first);
    finder.learn_what_is_said(&request.prompt);
    for message in request.messages.iter().flatten() {
        finder.learn_what_is_said(&message.content);
    }
    let mut some = false;
    let mut blank = |text: &mut String, printed: bool| {
        if let Some(without) = finder.known.blanked(text, printed, GAP) {
            *text = without;
            some = true;
        }
    };
    blank(&mut request.prompt, false);
    for message in request.messages.iter_mut().flatten() {
        let printed = message.role != "user" || message.content.trim().contains('\n');
        blank(&mut message.content, printed);
        for call in &mut message.calls {
            super::gate::in_every_text(&mut call.input, &mut |text| {
                let mut text = text.to_string();
                blank(&mut text, false);
                text
            });
        }
    }
    if some {
        say_so(request);
    }
    if !finder.is_through() {
        get_ready();
    }
}

/// The same for a text that is only read out.
pub(super) fn keep_in(text: &str) -> String {
    let mut finder = finder();
    let finder = finder.as_mut().expect("it was just made");
    let first = finder.round_never_ended();
    look_again(finder, first);
    finder.learn_what_is_said(text);
    let without = finder.known.blanked(text, false, GAP);
    without.unwrap_or_else(|| text.to_string())
}

/// Whoever answers is told why there is a gap, and what can be done.
fn say_so(request: &mut LlmRequest) {
    let about = t!("gate.about_the_gap", gap = t!("gate.a_password"));
    let Some(messages) = &mut request.messages else {
        request.prompt = format!("{}\n\n{about}", request.prompt);
        return;
    };
    match messages.iter_mut().find(|one| one.role == "system") {
        Some(first) => first.content = format!("{}\n\n{about}", first.content),
        None => messages.insert(0, LlmChatMessage::new("system", about)),
    }
}

fn in_each_text(value: &serde_json::Value, look: &mut dyn FnMut(&str)) {
    match value {
        serde_json::Value::String(text) => look(text),
        serde_json::Value::Array(all) => all.iter().for_each(|one| in_each_text(one, look)),
        serde_json::Value::Object(all) => all.values().for_each(|one| in_each_text(one, look)),
        _ => {}
    }
}

/// The command stands above what it printed, after a "yes" as well.
fn comes_from_a_keeper(content: &str) -> bool {
    let mut runs = content.split("\n$ ");
    let first = runs.next().and_then(|text| text.strip_prefix("$ "));
    let mut commands = first.into_iter().chain(runs);
    commands.any(|text| asks_a_keeper(text.split(find::OUTPUT).next().unwrap_or(text)))
}

/// Programs that hand out a password when they are asked, and what else has
/// to stand there. No file has it that could be read before.
const KEEPERS: &[(&str, &[&str])] = &[
    ("secret-tool", &[]),
    ("nmcli", &["-s", "--show-secrets", "psk"]),
    ("pass", &[]),
    ("gopass", &[]),
    ("gpg", &[]),
    ("gpg2", &[]),
    ("bw", &[]),
    ("op", &[]),
    ("rbw", &[]),
    ("keepassxc-cli", &[]),
    ("keyctl", &[]),
    ("keyring", &[]),
    ("gh", &["token"]),
    ("gcloud", &["auth"]),
    ("aws", &["configure"]),
];

/// Only a program that runs is one: a folder can be called "bw" as well.
fn asks_a_keeper(command: &str) -> bool {
    command.contains("system-connections")
        || command
            .split(|c: char| "\n;|&()`{}".contains(c))
            .any(one_asks_a_keeper)
}

fn one_asks_a_keeper(command: &str) -> bool {
    /// What stands in front of the program that is meant.
    const IN_FRONT: &[&str] = &[
        "sudo", "doas", "env", "exec", "command", "nohup", "time", "timeout", "xargs", "nice",
        "watch", "if", "then", "else", "do", "while", "until", "!",
    ];
    const SHELLS: &[&str] = &[
        "bash", "sh", "zsh", "dash", "fish", "eval", "python3", "python",
    ];
    let bare = |word: &str| word.trim_matches(['"', '\'']).to_string();
    let words: Vec<String> = command.split_whitespace().map(bare).collect();
    for (at, word) in words.iter().enumerate() {
        let name = word.rsplit('/').next().unwrap_or(word);
        let rest = &words[at + 1..];
        // `pass` alone does nothing in a script, and shows no password here.
        let says_more = rest.first().is_some_and(|next| !next.starts_with('#'));
        let is_one = KEEPERS.iter().any(|(keeper, with)| {
            let fits = |word: &String| with.iter().any(|part| word.contains(part));
            *keeper == name && says_more && (with.is_empty() || rest.iter().any(fits))
        });
        if is_one {
            return true;
        }
        // A shell is given another one to run, with its name in there.
        let leads = IN_FRONT.contains(&name)
            || SHELLS.contains(&name)
            || word.starts_with('-')
            // What belongs to that: "sudo -u root".
            || at > 1 && words[at - 1].starts_with('-')
            || word.contains('=')
            || word.parse::<f64>().is_ok();
        if !leads {
            return false;
        }
    }
    false
}

/// "/srv/shop/.env:KEY=x": a file that a search came by, wherever it lies.
fn names_of_files(text: &str, finder: &mut Finder) {
    for line in text.lines().filter(|line| line.starts_with('/')) {
        let name = line.split(':').next().unwrap_or(line);
        if name.len() < 300 {
            finder.maybe_a_secret(std::path::Path::new(name));
        }
    }
}

/// How long the door took, for a test on this computer.
#[doc(hidden)]
pub fn takes(request: &mut LlmRequest) -> Duration {
    let start = Instant::now();
    keep(request);
    start.elapsed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_program_that_runs_hands_out_passwords() {
        for command in [
            "bw get password bank",
            "cd ~; pass show wifi",
            "echo hi\nsudo -u root gpg -d a.gpg",
            "x=$(secret-tool lookup a b); echo $x",
            "bash -c 'op read op://a/b'",
            "nmcli -s con show home",
            "nmcli -g 802-11-wireless-security.psk c show a",
            "python3 -m keyring get a b",
            "sudo cat /etc/NetworkManager/system-connections/a",
            "/usr/bin/gh auth token",
            "ls | xargs -n1 pass show",
        ] {
            assert!(asks_a_keeper(command), "{command}");
            let shown = format!("$ {command}\nin ~\nexit code 0\n--- output ---\nx");
            assert!(comes_from_a_keeper(&shown), "{command}");
        }
        for command in [
            "mkdir -p bw && ls bw/",
            "convert a.jpg bw/a.jpg; identify bw/*",
            "python3 - <<'P'\ntry:\n    x()\nexcept OSError:\n    pass\nP",
            "ls ~/pass the-op",
            "nmcli device status",
            "gh repo list",
        ] {
            assert!(!asks_a_keeper(command), "{command}");
        }
    }
}
