// ============================================================================
// File: talkos-core/src/core/assistant/gate.rs
// Module: Cloud Gate (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The one door out of this computer. Every question for a cloud model and
// every text for a cloud voice goes through here.
//
//   - Permit: a cloud model can only be reached with a `Permit`, and only
//     this file can make one, because its field is private to this file.
//   - Before anything leaves: the request is checked, stripped of secrets,
//     also of the ones that `stays_here` knows from this computer, and written
//     to a local ledger. So "what did you send?" always has a complete answer.
//   - A request that can not be recorded is not sent.
//   - The ledger is a file with one JSON entry on each line, which only the
//     user can read.
// ============================================================================

use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::stays_here::{self, in_words};
use crate::core::ai_router::{LlmChatMessage, LlmError, LlmRequest, LlmResponse};
use crate::core::exec::journal::redact;
use crate::core::paths;

/// When the ledger passes this, the older half is dropped.
const MAX_BYTES: u64 = 8 * 1024 * 1024;

/// How an entry starts that was said out loud, not asked.
pub const ALOUD: &str = "[said out loud]\n";

// ============================================================================
// Public API: Permits and Models
// ============================================================================

/// Proof that a request went through the gate.
pub struct Permit(());

/// A model on someone else's computer.
pub trait CloudModel: Send + Sync {
    /// The name of the model, for the ledger.
    fn model(&self) -> &str;
    /// The computer that receives the text, such as `api.example.com`.
    fn host(&self) -> &str;
    /// Asks the model and returns its whole answer. `on_text` gets the pieces
    /// of it as they come. The permit is not read: that it exists is the proof.
    fn ask(
        &self,
        permit: &Permit,
        request: LlmRequest,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse, LlmError>;
}

/// Something of the user's that would go along with a question, as words that
/// the user can recognise: "your last command and its error".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Personal(pub String);

/// One entry of the ledger: something that went out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sent {
    pub time_utc_ms: i64,
    pub host: String,
    pub model: String,
    /// Labels of the user's own material that was included.
    pub included: Vec<String>,
    /// Exactly what was sent, after secrets were removed.
    pub text: String,
}

/// Why nothing came back from the gate.
#[derive(Debug)]
pub enum Refused {
    /// The user has to agree to these going out.
    NeedsConsent(Vec<Personal>),
    /// It was allowed, but it could not be recorded, or the cloud gave an
    /// error.
    Failed(LlmError),
}

// ============================================================================
// Internal Helpers: Names
// ============================================================================

/// Words that say who and where the user is, and what stands in for them. A
/// stand-in is no word that anybody writes, so it can be turned back: a file
/// with the name in it is still found by what the answer calls it.
pub(super) struct Names(Vec<(String, &'static str)>);

/// What stands in for the login name.
const THE_USER: &str = "my-login";
/// What stands in for the name of the computer.
const THIS_COMPUTER: &str = "my-computer";

impl Names {
    /// Collects the names of this computer: the home folder, the login name and
    /// the host name, each with its stand-in.
    pub(super) fn of_this_computer() -> Self {
        let mut names = Vec::new();
        let home = paths::home_dir();
        if let Some(user) = home.file_name().map(|n| n.to_string_lossy().into_owned()) {
            names.push((home.display().to_string(), "~"));
            // Somebody called "rose" writes about roses too.
            if !super::slips::in_their_language(&user) {
                names.push((user, THE_USER));
            }
        }
        let host = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
        names.push((host.trim().to_string(), THIS_COMPUTER));
        // Longest first, so a name inside another doesn't spoil it.
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        Self(names)
    }

    /// Puts the names back into a text that came from the cloud. "~" stays,
    /// because the shell reads it as the home folder anyway.
    fn back(&self, text: &str) -> String {
        let mut text = text.to_string();
        for (name, stand_in) in &self.0 {
            if *stand_in != "~" {
                text = text.replace(stand_in, name);
            }
        }
        text
    }

    /// Replaces the names with their stand-ins, wherever they stand as whole words.
    /// Very short names and common ones like "root" stay, because they tell
    /// nothing.
    pub(super) fn hide(&self, text: &str) -> String {
        const COMMON: [&str; 7] = [
            "root",
            "user",
            "home",
            "ubuntu",
            "admin",
            "localhost",
            "computer",
        ];
        let part_of_word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let mut text = text.to_string();
        for (name, stand_in) in &self.0 {
            if name.len() < 3 || COMMON.contains(&name.as_str()) {
                continue;
            }
            let mut hidden = String::with_capacity(text.len());
            // `rest` is where the part begins that was not copied yet. A name
            // inside a longer word is skipped, and is copied with the text
            // around it later.
            let mut rest = 0;
            for (at, _) in text.match_indices(name.as_str()) {
                let end = at + name.len();
                if part_of_word(text[..at].chars().next_back())
                    || part_of_word(text[end..].chars().next())
                {
                    continue;
                }
                hidden.push_str(&text[rest..at]);
                hidden.push_str(stand_in);
                rest = end;
            }
            hidden.push_str(&text[rest..]);
            text = hidden;
        }
        text
    }
}

/// Changes every piece of text in what a tool was called with, also in lists and
/// objects inside it. Numbers and the names of the fields stay.
pub(super) fn in_every_text(value: &mut serde_json::Value, change: &mut dyn FnMut(&str) -> String) {
    match value {
        serde_json::Value::String(text) => *text = change(text),
        serde_json::Value::Array(all) => all.iter_mut().for_each(|one| in_every_text(one, change)),
        serde_json::Value::Object(all) => {
            all.values_mut().for_each(|one| in_every_text(one, change));
        }
        _ => {}
    }
}

// ============================================================================
// Public API: The Gate
// ============================================================================

/// The gate itself. A copy of it writes to the same ledger.
#[derive(Clone)]
pub struct Gate {
    /// The file in which everything that went out is written down.
    ledger: PathBuf,
    /// A private chat is going on. Shared with every copy of this gate.
    no_words: Arc<AtomicBool>,
}

/// What the list of what went out says in place of the words.
const NO_WORDS: &str = "(from a private chat, so the words aren't kept)";

impl Default for Gate {
    /// The gate with the ledger in the folder for logs.
    fn default() -> Self {
        Self::at(crate::core::stores::at("logs").join("cloud.jsonl"))
    }
}

impl Gate {
    /// A gate with its ledger at this path. The file is made with the first
    /// entry.
    pub fn at(ledger: PathBuf) -> Self {
        Self {
            ledger,
            no_words: Arc::default(),
        }
    }

    /// Sets whether a private chat is going on. While it is, the ledger says that
    /// something went out, and not what.
    pub fn write_no_words(&self, private: bool) {
        self.no_words.store(private, Ordering::Relaxed);
    }

    /// Sends a question out, if that is allowed, and returns the answer.
    ///
    /// `personal` lists what of the user's goes along. `agreed` means the user
    /// said yes to these items for this question, or turned on sharing in the
    /// settings. `on_text` gets the answer piece by piece.
    pub fn send(
        &self,
        cloud: &Arc<dyn CloudModel>,
        mut request: LlmRequest,
        personal: &[Personal],
        agreed: bool,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse, Refused> {
        if !personal.is_empty() && !agreed {
            return Err(Refused::NeedsConsent(personal.to_vec()));
        }
        stays_here::keep(&mut request);
        let names = Names::of_this_computer();
        // One filter after the other: secrets, then names, then the marks of
        // `stays_here` are put into words.
        let clean = |text: &str| in_words(&names.hide(&redact(text)));
        request.prompt = clean(&request.prompt);
        for message in request.messages.iter_mut().flatten() {
            message.content = clean(&message.content);
            for call in &mut message.calls {
                in_every_text(&mut call.input, &mut |text| clean(text));
            }
        }
        let called = |m: &LlmChatMessage| -> String {
            let each = m.calls.iter();
            each.map(|call| format!("\n[calls {}] {}", call.name, call.input))
                .collect()
        };
        let text = match &request.messages {
            Some(messages) => messages
                .iter()
                .map(|m| format!("[{}]\n{}{}", m.role, m.content, called(m)))
                .collect::<Vec<_>>()
                .join("\n\n"),
            None => request.prompt.clone(),
        };
        let entry = Sent {
            time_utc_ms: chrono::Utc::now().timestamp_millis(),
            host: cloud.host().to_string(),
            model: cloud.model().to_string(),
            included: personal.iter().map(|p| p.0.clone()).collect(),
            text,
        };
        // This has to stay before `ask`: what can not be written down does not
        // go out.
        self.record(&entry).map_err(|e| {
            Refused::Failed(LlmError::Other(format!(
                "not sent, because it could not be recorded: {e}"
            )))
        })?;
        let answer = cloud.ask(&Permit(()), request, &mut |piece| {
            on_text(&names.back(piece))
        });
        let mut answer = answer.map_err(Refused::Failed)?;
        answer.text = names.back(&answer.text);
        for call in &mut answer.calls {
            in_every_text(&mut call.input, &mut |text| names.back(text));
        }
        Ok(answer)
    }

    /// Clears a text for a voice on another computer. Returns the text that may
    /// go there, and the permit for it.
    ///
    /// The user agreed to that by turning the cloud voice on, so there is no
    /// question here, but every word is written down like a question is, and
    /// secrets stay out.
    pub fn aloud(&self, host: &str, model: &str, text: &str) -> Result<(String, Permit), String> {
        let text = in_words(&redact(&stays_here::keep_in(text)));
        let entry = Sent {
            time_utc_ms: chrono::Utc::now().timestamp_millis(),
            host: host.to_string(),
            model: model.to_string(),
            included: Vec::new(),
            text: format!("{ALOUD}{text}"),
        };
        self.record(&entry)
            .map_err(|e| format!("not sent, because it could not be recorded: {e}"))?;
        Ok((text, Permit(())))
    }

    /// Notes that something of ours goes out from another program, which has a
    /// list of its own. One line here, so that this list never leaves anything
    /// out.
    pub(super) fn note(&self, host: &str, model: &str, what: &str) -> Result<(), String> {
        let entry = Sent {
            time_utc_ms: chrono::Utc::now().timestamp_millis(),
            host: host.to_string(),
            model: model.to_string(),
            included: Vec::new(),
            text: what.to_string(),
        };
        self.record(&entry).map_err(|e| e.to_string())
    }

    /// Writes one entry at the end of the ledger. In a private chat the words
    /// and the labels are left out.
    fn record(&self, entry: &Sent) -> std::io::Result<()> {
        if let Some(folder) = self.ledger.parent() {
            paths::create_private_dir(folder)?;
        }
        let line = if self.no_words.load(Ordering::Relaxed) {
            serde_json::to_string(&Sent {
                included: Vec::new(),
                text: NO_WORDS.into(),
                host: entry.host.clone(),
                model: entry.model.clone(),
                time_utc_ms: entry.time_utc_ms,
            })?
        } else {
            serde_json::to_string(entry)?
        };
        let mut ledger = self.locked()?;
        if ledger.metadata()?.len() > MAX_BYTES {
            ledger = self.without_the_older_half(ledger)?;
        }
        // In one piece, so nothing lands in the middle of it.
        ledger.write_all(format!("{line}\n").as_bytes())
    }

    /// Opens the ledger and locks it for everybody else until the file is closed.
    /// There may be more than one gate, and more than one program that has one.
    fn locked(&self) -> std::io::Result<File> {
        // The lock sits on the file and not on its name. While we waited for
        // it, another gate may have put a shorter ledger in its place. Then we
        // hold the old file and have to try again.
        loop {
            let mut options = OpenOptions::new();
            options.create(true).append(true).mode(0o600);
            let file = options.open(&self.ledger)?;
            // SAFETY: the file is open for as long as the call takes.
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // Someone may have put a new one in its place meanwhile.
            let ours = file.metadata()?.ino();
            if std::fs::metadata(&self.ledger).is_ok_and(|now| now.ino() == ours) {
                return Ok(file);
            }
        }
    }

    /// Drops the older half of the ledger and returns the new file, locked.
    ///
    /// It is written beside the old one and then put in its place, so a full disk
    /// or a power cut leaves the whole old one. The old one stays locked until
    /// then.
    fn without_the_older_half(&self, old: File) -> std::io::Result<File> {
        let text = std::fs::read_to_string(&self.ledger)?;
        let lines: Vec<&str> = text.lines().collect();
        let new = self.ledger.with_extension("new");
        // One that was left behind by a power cut goes first.
        let _ = std::fs::remove_file(&new);
        let mut options = OpenOptions::new();
        options.create_new(true).append(true).mode(0o600);
        let mut file = options.open(&new)?;
        // SAFETY: as above. It is locked before anyone can find it.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        file.write_all((lines[lines.len() / 2..].join("\n") + "\n").as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&new, &self.ledger)?;
        drop(old);
        Ok(file)
    }

    /// Returns everything that has gone out, oldest first. Lines that can not be
    /// read are skipped.
    pub fn history(&self) -> Vec<Sent> {
        std::fs::read_to_string(&self.ledger)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Proves that names are hidden as whole words only, and come back in an
    /// answer.
    #[test]
    fn names_of_the_user_and_computer_stay_home() {
        let names = Names(vec![
            ("robins-laptop".into(), THIS_COMPUTER),
            ("/home/robin".into(), "~"),
            ("robin".into(), THE_USER),
        ]);
        let text = "robin@robins-laptop:/home/robin/plan.txt is owned by robin, not robinson";
        assert_eq!(
            names.hide(text),
            "my-login@my-computer:~/plan.txt is owned by my-login, not robinson"
        );
        assert_eq!(
            names.back("mv 'my-login list.txt' ~/old"),
            "mv 'robin list.txt' ~/old"
        );
    }
    use std::sync::Mutex;

    /// Keeps what it was sent and answers with a fixed line.
    #[derive(Default)]
    pub(crate) struct FakeCloud {
        pub(crate) got: Mutex<Vec<LlmRequest>>,
        /// Nobody can reach it, and why.
        pub(crate) gone: Mutex<Option<String>>,
    }

    impl CloudModel for FakeCloud {
        /// A made-up name.
        fn model(&self) -> &str {
            "big-model"
        }
        /// A made-up host.
        fn host(&self) -> &str {
            "api.example.com"
        }
        /// Keeps the request and answers at once.
        fn ask(
            &self,
            _permit: &Permit,
            request: LlmRequest,
            on_text: &mut dyn FnMut(&str),
        ) -> Result<LlmResponse, LlmError> {
            self.got.lock().unwrap().push(request.clone());
            if let Some(why) = self.gone.lock().unwrap().clone() {
                return Err(LlmError::Transport(why));
            }
            on_text("from the cloud");
            Ok(LlmResponse {
                calls: Vec::new(),
                as_it_came: Vec::new(),
                request_id: request.request_id,
                conversation_id: request.conversation_id,
                model_used: "big-model".into(),
                text: "from the cloud".into(),
                total_duration_ms: None,
                load_duration_ms: None,
                eval_duration_ms: None,
                eval_count: None,
            })
        }
    }

    /// A request with one line of the user in it.
    fn question(text: &str) -> LlmRequest {
        LlmRequest {
            messages: Some(vec![LlmChatMessage::new("user", text)]),
            ..LlmRequest::default()
        }
    }

    /// Proves that nothing goes out or is recorded before the user agreed.
    #[test]
    fn personal_material_waits_for_a_yes() {
        let dir = tempfile::tempdir().unwrap();
        let gate = Gate::at(dir.path().join("cloud.jsonl"));
        let fake = Arc::new(FakeCloud::default());
        let cloud: Arc<dyn CloudModel> = fake.clone();
        let items = [Personal("your last command and its error".into())];

        let refused = gate.send(&cloud, question("why"), &items, false, &mut |_| {});
        assert!(matches!(refused, Err(Refused::NeedsConsent(list)) if list == items));
        assert!(fake.got.lock().unwrap().is_empty());
        assert!(gate.history().is_empty());

        gate.send(&cloud, question("why"), &items, true, &mut |_| {})
            .unwrap();
        assert_eq!(gate.history()[0].included, [items[0].0.clone()]);
    }

    /// Proves that a password is taken out, and that the ledger holds what was
    /// really sent.
    #[test]
    fn secrets_are_removed_and_the_ledger_shows_what_went_out() {
        let dir = tempfile::tempdir().unwrap();
        let gate = Gate::at(dir.path().join("cloud.jsonl"));
        let fake = Arc::new(FakeCloud::default());
        let cloud: Arc<dyn CloudModel> = fake.clone();
        gate.send(
            &cloud,
            question("why does --password hunter2 fail"),
            &[],
            false,
            &mut |_| {},
        )
        .unwrap();
        let sent = fake.got.lock().unwrap()[0].messages.clone().unwrap();
        assert!(!sent[0].content.contains("hunter2"));
        let entry = &gate.history()[0];
        assert_eq!(entry.host, "api.example.com");
        assert!(entry.text.contains(&sent[0].content));
    }

    /// Proves that a ledger that can not be written stops the request.
    #[test]
    fn nothing_is_sent_when_it_cannot_be_recorded() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the ledger should be.
        let gate = Gate::at(dir.path().to_path_buf());
        let fake = Arc::new(FakeCloud::default());
        let cloud: Arc<dyn CloudModel> = fake.clone();
        assert!(gate
            .send(&cloud, question("hi"), &[], false, &mut |_| {})
            .is_err());
        assert!(fake.got.lock().unwrap().is_empty());
    }
    /// Proves that several gates can write at once while the ledger is cut,
    /// that no new entry is lost, and that only the user can read the file.
    #[test]
    fn nothing_gets_lost_when_the_older_half_goes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("cloud.jsonl");
        let old = Sent {
            time_utc_ms: 1,
            host: "h".into(),
            model: "m".into(),
            included: Vec::new(),
            text: "x".repeat(4000),
        };
        let old = serde_json::to_string(&old).unwrap() + "\n";
        let many = MAX_BYTES as usize / old.len() + 1;
        std::fs::write(&ledger, old.repeat(many)).unwrap();
        // Each with a gate of its own, as the voice and the chat had.
        std::thread::scope(|all| {
            for one in 0..8 {
                let gate = Gate::at(ledger.clone());
                all.spawn(move || {
                    for n in 0..20 {
                        gate.aloud("h", "m", &format!("line {n} of {one}")).unwrap();
                    }
                });
            }
        });
        let kept = Gate::at(ledger.clone()).history();
        assert_eq!(
            std::fs::read_to_string(&ledger).unwrap().lines().count(),
            kept.len()
        );
        let new = kept.iter().filter(|s| s.text.contains("line ")).count();
        assert_eq!(new, 160);
        assert!(kept.len() < many);
        let mode = std::fs::metadata(&ledger).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

// END OF FILE
