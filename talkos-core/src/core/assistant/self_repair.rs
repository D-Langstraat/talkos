//! TalkOS looking at itself, and changing itself when the user agrees.
//!
//! A change goes through fixed steps: find the evidence, propose an edit, build
//! and test it in a separate copy, show it, and only then, on the user's yes,
//! keep it. One step undoes it. No change is ever applied unattended, and the
//! parts that keep the user safe cannot be changed this way at all.

use super::brain::{NoAnswer, Task};
use super::engine::{readable, Assistant, OnProgress, Pending, Session};
use super::explain::{self, Evidence};
use super::reply::{Progress, Reply};
use crate::core::exec::lock;
use crate::core::exec::plan::quote;
use crate::core::exec::runner::Runner;
use crate::core::paths;
use crate::core::semantic_search::log_discovery::{discover_logs, LogDiscoveryConfig};
use crate::core::settings::SelfSettings;
use crate::core::text::shorten;
use crate::core::this_version;
use crate::core::undo::{Change, PutBack};
use crate::interprocess_communication::messages::{SearchOptions, SearchScope, SearchSource};
use crate::t;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

const GIT_TIMEOUT: Duration = Duration::from_secs(60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(20 * 60);

/// Files a self-change may not touch: what decides if a command is safe, which
/// folders are closed to him, what counts as a yes, how far a job goes by itself, who may talk to the service, what
/// may leave the computer or be looked at, how things are undone and deleted,
/// this file, what is installed, and the tests that watch over all of it.
const PROTECTED: &[&str] = &[
    "/core/exec/",
    "/core/undo.rs",
    "/core/stores.rs",
    "/assistant/folder_levels.rs",
    "/assistant/gate.rs",
    "/assistant/look.rs",
    "/assistant/look.js",
    "/assistant/looked_up.rs",
    "/assistant/safe.rs",
    "/assistant/work.rs",
    "/assistant/yes_or_no.rs",
    "/assistant/with_tools.rs",
    "/assistant/others_words.rs",
    "/assistant/permissions.rs",
    "/assistant/goes_along.rs",
    "/assistant/hidden_places.rs",
    "/assistant/straight.rs",
    "/assistant/old_talk.rs",
    "/assistant/save_it.rs",
    "/assistant/read_in.rs",
    "/assistant/stays_here/",
    "/assistant/cut_off.rs",
    "/assistant/installers.rs",
    "/assistant/brain.rs",
    "/core/keys.rs",
    "/talkos-service/src/who.rs",
    "/talkos-service/src/server.rs",
    "/talkos-service/src/bin/talkos-lock.rs",
    "/assistant/self_repair.rs",
    "/tests/",
    "/packaging/",
    "/.github/",
    "/build.rs",
    "/Cargo.toml",
    "/Cargo.lock",
];

/// The code that a self-change may touch, as long as it isn't on the list above.
/// Whatever is written later is closed until somebody puts it here, so nothing
/// that watches over him is open because it was forgotten.
const MAY_CHANGE: &[&str] = &[
    "/talkos-core/lang/",
    "/talkos-core/src/core/assistant/",
    "/talkos-core/src/core/calc/",
    "/talkos-core/src/core/canon/",
    "/talkos-core/src/core/characters/",
    "/talkos-core/src/core/day_by_day/",
    "/talkos-core/src/core/desktop/",
    "/talkos-core/src/core/files/",
    "/talkos-core/src/core/manual/",
    "/talkos-core/src/core/semantic_search/",
    "/talkos-core/src/core/skills/",
    "/talkos-core/src/core/tts/",
    "/talkos-core/src/core/ways/",
    "/talkos-overlay/src/",
];

/// Whether a self-change may touch this file. Plain text runs nowhere, so it's
/// open everywhere outside of the first list.
///
/// In: the path in the project, with one "/" in front of each part.
fn may_change(path: &str) -> bool {
    let is_text = path.ends_with(".md") || path.ends_with(".txt");
    let is_open = is_text || MAY_CHANGE.iter().any(|open| path.starts_with(open));
    is_open && !PROTECTED.iter().any(|kept| path.contains(kept))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    pub file: String,
    /// Text to replace. It has to appear in the file exactly once.
    pub find: String,
    pub replace: String,
}

/// An edit that has been tried out in a copy.
#[derive(Debug, Clone)]
pub struct Proposal {
    pub why: String,
    pub diff: String,
    /// What the build and tests said, when they failed.
    pub problem: Option<String>,
    copy: PathBuf,
}

/// Where it is written which version a changed one was made from.
pub fn made_from(program: &Path) -> PathBuf {
    program.with_extension("made-from")
}

/// A newer TalkOS was installed since then. It has everything that was put
/// right in between, and the changed one doesn't.
pub fn is_left_behind(program: &Path) -> bool {
    std::fs::read_to_string(made_from(program)).map_or(true, |of| of.trim() != this_version())
}

impl Proposal {
    /// Throw the copy away.
    pub fn discard(&self) {
        let _ = std::fs::remove_dir_all(&self.copy);
    }
}

/// TalkOS's own source, kept under the user's data folder so that a change
/// never touches the installed files or anyone's working copy.
pub struct Workshop<'a> {
    folder: PathBuf,
    runner: &'a dyn Runner,
    settings: &'a SelfSettings,
}

impl<'a> Workshop<'a> {
    pub fn open(
        folder: PathBuf,
        original: &Path,
        runner: &'a dyn Runner,
        settings: &'a SelfSettings,
    ) -> Result<Self, String> {
        let shop = Self {
            folder,
            runner,
            settings,
        };
        if !shop.source().join(".git").exists() {
            paths::create_private_dir(&shop.folder).map_err(|e| e.to_string())?;
            // Without history: the source came as plain files with a package.
            let from = quote(&original.to_string_lossy());
            let to = quote(&shop.source().to_string_lossy());
            let command = if original.join(".git").exists() {
                format!("git clone --quiet --no-hardlinks {from} {to}")
            } else {
                format!(
                    "cp -r {from} {to} && cd {to} && git init --quiet && git add -A -f . && {} -m 'As installed'",
                    Self::COMMIT
                )
            };
            shop.run(&command, &shop.folder, GIT_TIMEOUT)?;
        }
        Ok(shop)
    }

    const COMMIT: &'static str =
        "git -c user.name=TalkOS -c user.email=talkos@localhost -c commit.gpgsign=false commit --quiet";

    fn source(&self) -> PathBuf {
        self.folder.join("source")
    }

    fn program(&self) -> PathBuf {
        self.folder.join("bin").join("talkosd")
    }

    fn run(&self, command: &str, cwd: &Path, timeout: Duration) -> Result<String, String> {
        let outcome = self.runner.run(command, cwd, timeout);
        if outcome.success() {
            return Ok(outcome.stdout);
        }
        let text = format!("{}\n{}", outcome.stdout, outcome.stderr);
        Err(what_failed(&text))
    }

    /// Make the edit in a fresh copy. Nothing of it runs yet.
    pub fn draw_up(&self, why: &str, edits: &[Edit]) -> Result<Proposal, String> {
        // One for each idea, so that a yes never keeps another one.
        let tries = self.folder.join("tries");
        let _ = std::fs::remove_dir_all(&tries);
        std::fs::create_dir_all(&tries).map_err(|e| e.to_string())?;
        let copy = tries.join(chrono::Local::now().format("%H%M%S%f").to_string());
        self.run(
            &format!(
                "git clone --quiet --no-hardlinks {} {}",
                quote(&self.source().to_string_lossy()),
                quote(&copy.to_string_lossy())
            ),
            &self.folder,
            GIT_TIMEOUT,
        )?;
        let made = edits.iter().try_for_each(|edit| make(&copy, edit));
        if let Err(e) = made {
            let _ = std::fs::remove_dir_all(&copy);
            return Err(e);
        }
        let diff = self.run("git diff", &copy, GIT_TIMEOUT)?;
        if diff.trim().is_empty() {
            let _ = std::fs::remove_dir_all(&copy);
            return Err("the edit changes nothing".to_string());
        }
        Ok(Proposal {
            why: why.to_string(),
            diff,
            problem: Some(t!("self_repair.not_tested").to_string()),
            copy,
        })
    }

    /// Build it and test it there. That runs what a model wrote, so it comes
    /// after a yes to what was shown.
    pub fn try_out(&self, proposal: &mut Proposal) -> Result<(), String> {
        self.is_as_shown(proposal)?;
        let check = format!(
            "export CARGO_TARGET_DIR={}; {}",
            quote(&self.folder.join("target").to_string_lossy()),
            self.settings.check
        );
        let test = || self.run(&check, &proposal.copy, CHECK_TIMEOUT);
        proposal.problem = lock::as_one_of(lock::For::AModel, test).err();
        Ok(())
    }

    /// A yes is for the edit that was shown, and for nothing else in there.
    fn is_as_shown(&self, proposal: &Proposal) -> Result<(), String> {
        let now = self.run("git diff", &proposal.copy, GIT_TIMEOUT)?;
        let new = "git ls-files --others --exclude-standard";
        let new = self.run(new, &proposal.copy, GIT_TIMEOUT)?;
        match now == proposal.diff && new.trim().is_empty() {
            true => Ok(()),
            false => Err(t!("self_repair.not_as_shown").to_string()),
        }
    }

    /// Keep a tested edit: record it and put the new program in place for the
    /// next start.
    pub fn keep(&self, proposal: &Proposal) -> Result<(), String> {
        if proposal.problem.is_some() {
            return Err("it didn't pass its tests".to_string());
        }
        self.is_as_shown(proposal)?;
        let copy = quote(&proposal.copy.to_string_lossy());
        let target = self.folder.join("target");
        self.run(
            &format!(
                "export CARGO_TARGET_DIR={}; {}",
                quote(&target.to_string_lossy()),
                self.settings.build
            ),
            &proposal.copy,
            CHECK_TIMEOUT,
        )?;
        // Building it runs what is in there.
        self.is_as_shown(proposal)?;
        let message = t!("self_repair.self_change", why = shorten(&proposal.why, 200));
        self.run(
            &format!("git add -A && {} -m {}", Self::COMMIT, quote(&message)),
            &proposal.copy,
            GIT_TIMEOUT,
        )?;
        self.run(
            &format!("git pull --quiet --ff-only {copy} HEAD"),
            &self.source(),
            GIT_TIMEOUT,
        )?;
        let built = target.join("release").join("talkosd");
        if built.is_file() {
            let program = self.program();
            let folder = self.folder.join("bin");
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            if program.is_file() {
                let _ = std::fs::rename(&program, folder.join("talkosd.before"));
            }
            std::fs::copy(&built, &program).map_err(|e| e.to_string())?;
            let made_from = made_from(&program);
            std::fs::write(made_from, this_version()).map_err(|e| e.to_string())?;
        }
        proposal.discard();
        Ok(())
    }

    /// What the last self-change was, if there is one to undo.
    pub fn last_change(&self) -> Option<String> {
        self.run("git log -1 --format=%s", &self.source(), GIT_TIMEOUT)
            .ok()?
            .trim()
            .strip_prefix("Self-change: ")
            .map(str::to_string)
    }

    pub fn undo(&self) -> Result<(), String> {
        self.last_change().ok_or("there is no change to undo")?;
        // The change was only ever recorded here, so dropping it is complete.
        self.run(
            "git reset --quiet --hard HEAD~1",
            &self.source(),
            GIT_TIMEOUT,
        )?;
        let before = self.folder.join("bin").join("talkosd.before");
        let program = self.program();
        if before.is_file() {
            std::fs::rename(&before, &program).map_err(|e| e.to_string())?;
        } else if program.is_file() {
            std::fs::remove_file(&program).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// The errors in a long build or test run, or its end if none stand out.
fn what_failed(text: &str) -> String {
    let lines: Vec<&str> = text.trim().lines().collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut follow = 0;
    for line in &lines {
        if line.starts_with("error") || line.contains(" panicked at ") || line.ends_with("FAILED") {
            follow = 7;
        } else if line.trim().is_empty() && follow < 6 {
            follow = 0;
        }
        if follow > 0 {
            follow -= 1;
            kept.push(line);
        }
    }
    if kept.is_empty() {
        return lines[lines.len().saturating_sub(40)..].join("\n");
    }
    kept.truncate(40);
    kept.join("\n")
}

fn make(root: &Path, edit: &Edit) -> Result<(), String> {
    let path = Path::new(&edit.file);
    let inside = path.components().all(|c| matches!(c, Component::Normal(_)));
    if !inside || !root.join(path).is_file() {
        return Err(format!("there is no file {}", edit.file));
    }
    // As the file system reads it, so "exec//safety.rs" doesn't slip by.
    let slashed: String = path
        .components()
        .map(|c| format!("/{}", c.as_os_str().to_string_lossy()))
        .collect();
    if !may_change(&slashed) {
        return Err(t!("self_repair.keeps_you_safe_so_im_not", file = edit.file));
    }
    let full = root.join(path);
    // A link could lead to a file that is kept, or out of the copy.
    let really = |path: &Path| path.canonicalize().map_err(|e| e.to_string());
    if really(&full)? != really(root)?.join(path) {
        return Err(t!("self_repair.is_a_link", file = edit.file));
    }
    let text = std::fs::read_to_string(&full).map_err(|e| e.to_string())?;
    match text.matches(&edit.find).count() {
        _ if edit.find.trim().is_empty() => Err("the edit names nothing to replace".to_string()),
        1 => crate::core::keep::write(&full, text.replacen(&edit.find, &edit.replace, 1))
            .map_err(|e| e.to_string()),
        0 => Err(format!("the text to replace isn't in {}", edit.file)),
        n => Err(format!("the text to replace is in {} {n} times", edit.file)),
    }
}

/// Words that say what kind of question it is rather than what it is about.
const ABOUT_ITSELF: &[&str] = &[
    "your", "you", "yourself", "own", "code", "source", "logs", "log", "check", "look", "at", "in",
    "for", "the", "a", "how", "does", "do", "is", "there", "any", "talkos", "fix", "change",
    "make", "improve", "it", "that", "this", "to", "of", "and", "why", "where", "what", "handle",
    "handles", "work", "works", "please", "show", "me", "read", "search", "find", "explain", "are",
    "with",
];

fn subject(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty() && !ABOUT_ITSELF.contains(&w.to_lowercase().as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

impl Assistant {
    /// Passages of TalkOS's own code that fit the words.
    fn own_code(&self, about: &str, count: usize) -> Vec<Evidence> {
        if about.trim().is_empty() {
            return Vec::new();
        }
        let scope = SearchScope {
            sources: Some(vec![SearchSource::Code]),
            ..SearchScope::default()
        };
        let options = SearchOptions {
            top_k: count,
            min_score: Some(0.1),
        };
        self.search
            .find(about, &scope, &options, self.parts.embedder.as_deref())
            .into_iter()
            .map(|p| {
                Evidence::public(
                    t!(
                        "self_repair.lines",
                        path = p.path,
                        start_line = p.start_line,
                        end_line = p.end_line
                    ),
                    p.text,
                )
            })
            .collect()
    }

    /// Recent warnings, errors and failed commands from the logs.
    fn own_troubles(&self) -> Vec<Evidence> {
        let mut found = Vec::new();
        let logs = discover_logs(&LogDiscoveryConfig::default()).unwrap_or_default();
        for log in logs.iter().take(5) {
            let text = std::fs::read_to_string(&log.abs_path).unwrap_or_default();
            let lines: Vec<&str> = text
                .lines()
                .filter(|l| l.contains("][WARN]") || l.contains("][ERROR]"))
                .collect();
            if !lines.is_empty() {
                let recent = &lines[lines.len().saturating_sub(12)..];
                let from = recent[0].split(']').next().unwrap_or_default();
                found.push(Evidence::new(
                    format!("my log from {}", from.trim_start_matches('[')),
                    recent.join("\n"),
                ));
            }
        }
        let failed: Vec<_> = self
            .parts
            .journal
            .read()
            .into_iter()
            .rev()
            .filter(|r| r.failed())
            .take(3)
            .collect();
        found.extend(failed.iter().map(Evidence::command));
        found.truncate(4);
        found
    }

    pub(super) fn inspect_self(
        &mut self,
        session: &mut Session,
        question: &str,
        progress: OnProgress,
    ) -> Reply {
        let lower = question.to_lowercase();
        let about_trouble = [
            "log", "error", "wrong", "fail", "broke", "problem", "slow", "crash",
        ]
        .iter()
        .any(|w| lower.contains(w));
        progress(Progress::Doing(t!("self_repair.looking_at_myself").into()));
        let mut evidence = if about_trouble {
            self.own_troubles()
        } else {
            Vec::new()
        };
        if evidence.is_empty() || lower.contains("code") {
            evidence.extend(self.own_code(&subject(question), 3));
        }
        if evidence.is_empty() {
            return if about_trouble {
                Reply::say(t!("self_repair.my_logs_are_clean_nothing_has"))
            } else {
                Reply::sorry(t!("self_repair.i_couldnt_find_that_in_my"))
            };
        }
        session.results = evidence.clone();
        let ask = format!(
            "This evidence is from you, TalkOS: your own code and logs. The user asks: {question}"
        );
        self.explain_evidence(session, &ask, evidence, progress)
    }

    fn workshop(&self) -> Result<Workshop<'_>, String> {
        let original = self
            .parts
            .source_code
            .as_deref()
            .ok_or("my source code isn't on this computer")?;
        Workshop::open(
            crate::core::stores::at("self"),
            original,
            self.parts.runner.as_ref(),
            &self.settings.self_repair,
        )
    }

    pub(super) fn improve_self(
        &mut self,
        session: &mut Session,
        request: &str,
        progress: OnProgress,
    ) -> Reply {
        if self.is_private() {
            return Reply::sorry(t!("self_repair.i_write_down_every_change_to"))
                .choice(t!("self_repair.end_it"), "end the private chat");
        }
        progress(Progress::Doing(
            t!("self_repair.reading_my_own_code").into(),
        ));
        if let Err(e) = self.workshop() {
            return Reply::sorry(t!("self_repair.i_cant_work_on_myself_here", e = e));
        }
        let code = self.own_code(&subject(request), 4);
        if code.is_empty() {
            return Reply::sorry(t!("self_repair.i_couldnt_find_the_code_for"));
        }
        let mut evidence = code;
        evidence.extend(self.own_troubles().into_iter().take(1));
        let origins: Vec<String> = evidence.iter().map(|e| e.origin.clone()).collect();

        let mut question = explain::question(
            &format!(
                "This is your own code. The user asks for this change: {request}\n\
                 Propose the smallest edit that does it. Copy the text to replace exactly from \
                 the evidence, long enough to appear only once in its file. `file` is the path \
                 named with the evidence, without the line numbers. `why` is one short sentence \
                 to the user about what will be different, without words like evidence."
            ),
            &evidence,
            &self.persona(),
        );
        question.task = Task::Code;
        question.max_tokens = Some(1_200);
        question.schema = Some(json!({
            "type": "object",
            "properties": {
                "why": { "type": "string" },
                "file": { "type": "string" },
                "find": { "type": "string" },
                "replace": { "type": "string" }
            },
            "required": ["why", "file", "find", "replace"]
        }));

        progress(Progress::Doing(
            t!("self_repair.working_out_an_edit").into(),
        ));
        let answer = match self.brain.ask(&question, false, &mut |_| {}) {
            Ok(answer) => answer,
            Err(NoAnswer::NeedsConsent(items)) => {
                return Reply::sorry(t!(
                    "self_repair.id_have_to_send_to_the",
                    what = items
                        .into_iter()
                        .map(|p| p.0)
                        .collect::<Vec<_>>()
                        .join(" and ")
                ))
            }
            Err(NoAnswer::Unavailable(why)) => {
                session.results = evidence.clone();
                return Reply::sorry(t!("self_repair.i_found_the_code_its_about", why = why))
                    .evidence(origins);
            }
        };
        let parsed: serde_json::Value = super::brain::json_in(&answer.text);
        let field = |name: &str| parsed[name].as_str().unwrap_or_default().to_string();
        let edit = Edit {
            file: field("file"),
            find: field("find"),
            replace: field("replace"),
        };
        let why = field("why");

        let drawn = self
            .workshop()
            .and_then(|shop| shop.draw_up(&why, std::slice::from_ref(&edit)));
        let mut reply = match drawn {
            Err(e) => Reply::sorry(t!("self_repair.my_first_idea_doesnt_hold_up", e = e)),
            Ok(proposal) => {
                let asks = t!("self_repair.may_i_test_it", why = why);
                let reply = Reply::ask(asks, "yes").details(proposal.diff.clone());
                session.pending = Some(Pending::SelfTry(proposal));
                reply
            }
        };
        reply.source = answer.source;
        reply.evidence(origins)
    }

    pub(super) fn test_self_change(
        &mut self,
        session: &mut Session,
        mut proposal: Proposal,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing(
            t!("self_repair.testing_it_in_a_separate_copy").into(),
        ));
        let why = proposal.why.clone();
        let tried = self.workshop().and_then(|shop| shop.try_out(&mut proposal));
        if let Err(e) = tried {
            proposal.discard();
            return Reply::sorry(t!("self_repair.my_first_idea_doesnt_hold_up", e = e));
        }
        if let Some(problem) = &proposal.problem {
            // For the log. Nobody asked to read code.
            self.log("INFO", &format!("an edit didn't pass: {problem}"));
            proposal.discard();
            return Reply::sorry(t!("self_repair.i_tried_an_edit_in_a", why = why));
        }
        let asks = t!("self_repair.it_passes_my_tests_in_a", why = why);
        let reply = Reply::ask(asks, "yes").details(proposal.diff.clone());
        session.pending = Some(Pending::SelfChange(proposal));
        reply
    }

    pub(super) fn apply_self_change(&mut self, proposal: Proposal, progress: OnProgress) -> Reply {
        progress(Progress::Doing(
            t!("self_repair.building_the_new_version").into(),
        ));
        match self.workshop().and_then(|shop| shop.keep(&proposal)) {
            Ok(()) => {
                self.log("INFO", &format!("self-change kept: {}", proposal.why));
                let saved = self.parts.undo.add(Change {
                    asked: String::new(),
                    when: chrono::Local::now(),
                    about: format!("a change to my own code, {}", proposal.why),
                    set: Vec::new(),
                    undo: Vec::new(),
                    part_of: None,
                    own_code: true,
                    undone: false,
                    tried: false,
                    unwritten: false,
                });
                if let Err(e) = saved {
                    self.log("WARN", &format!("change not written down: {e}"));
                }
                Reply::say(t!("self_repair.done_ill_use_it_from_my"))
                    .choice(t!("self_repair.restart_talkos_now"), "restart talkos")
            }
            Err(e) => {
                proposal.discard();
                Reply::sorry(t!("self_repair.i_couldnt_put_it_in_place")).details(e)
            }
        }
    }

    pub(super) fn undo_self_change(&mut self, session: &mut Session) -> Reply {
        match self.workshop().map(|shop| shop.last_change()) {
            Ok(Some(what)) => {
                session.pending = Some(Pending::UndoSelfChange);
                Reply::ask(t!("self_repair.undo_this_one", what = what), "yes")
            }
            // They mean something else I changed.
            Ok(None) => self.put_back(session, &PutBack::Last),
            Err(e) => Reply::sorry(t!("self_repair.i_cant_tell", e = e)),
        }
    }

    pub(super) fn do_undo_self_change(&mut self, progress: OnProgress) -> Reply {
        progress(Progress::Doing(t!("self_repair.putting_it_back").into()));
        match self.workshop().and_then(|shop| shop.undo()) {
            Ok(()) => {
                self.log("INFO", "self-change undone");
                let mut all = self.parts.undo.all();
                if let Some(last) = all.iter_mut().rev().find(|c| c.own_code && !c.undone) {
                    last.undone = true;
                }
                if let Err(e) = self.parts.undo.save(all) {
                    self.log("WARN", &format!("undo not written down: {e}"));
                }
                Reply::say(t!("self_repair.its_undone_ill_be_back_to"))
                    .choice(t!("self_repair.restart_talkos_now"), "restart talkos")
            }
            Err(e) => Reply::sorry(t!("self_repair.i_couldnt_undo_it")).details(e),
        }
    }

    /// Have the code index ready before someone asks about it.
    pub(super) fn index_own_code(&mut self) {
        let Some(source) = self.parts.source_code.clone() else {
            return;
        };
        if readable(&source.join("Cargo.toml")).is_none() {
            return;
        }
        if let Err(e) = self.search.build_index(&source) {
            self.log("WARN", &format!("code index update failed: {e:?}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::exec::runner::BashRunner;

    fn original() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src/core/exec")).unwrap();
        std::fs::write(root.join("src/greet.txt"), "Hello thre\n").unwrap();
        std::fs::write(root.join("src/core/exec/safety.rs"), "never\n").unwrap();
        dir
    }

    #[test]
    fn a_failed_test_stands_out() {
        let run = "test a ... ok\ntest b ... FAILED\n\nthread 'b' panicked at src/x.rs:3:5:\n\
                   left: 1\nright: 2\n\nwarning: unused\n  --> Cargo.toml\n";
        let said = what_failed(run);
        assert!(
            said.contains("right: 2") && !said.contains("unused"),
            "{said}"
        );
        assert_eq!(what_failed("one\ntwo"), "one\ntwo");
    }

    fn settings() -> SelfSettings {
        SelfSettings {
            // Stands in for the build and tests.
            check: "grep -q Hello src/greet.txt".into(),
            build: "mkdir -p $CARGO_TARGET_DIR/release && cp src/greet.txt $CARGO_TARGET_DIR/release/talkosd".into(),
        }
    }

    /// Drawn up, agreed to, and tested.
    fn tried(shop: &Workshop, why: &str, edits: &[Edit]) -> Result<Proposal, String> {
        let mut proposal = shop.draw_up(why, edits)?;
        shop.try_out(&mut proposal)?;
        Ok(proposal)
    }

    #[test]
    fn nothing_of_an_edit_runs_before_a_yes_to_it() {
        let (original, data) = (original(), tempfile::tempdir().unwrap());
        let ran = data.path().join("ran");
        let settings = SelfSettings {
            check: format!("touch {}", ran.display()),
            ..settings()
        };
        let folder = data.path().join("s");
        let shop = Workshop::open(folder, original.path(), &BashRunner, &settings).unwrap();
        let mut idea = shop
            .draw_up("Fix it", &[edit("src/greet.txt", "thre", "there")])
            .unwrap();
        assert!(!ran.exists() && shop.keep(&idea).is_err());
        shop.try_out(&mut idea).unwrap();
        assert!(ran.exists() && idea.problem.is_none());
    }

    fn edit(file: &str, find: &str, replace: &str) -> Edit {
        Edit {
            file: file.into(),
            find: find.into(),
            replace: replace.into(),
        }
    }

    #[test]
    fn a_change_is_tried_kept_and_undone_without_touching_the_original() {
        let original = original();
        let data = tempfile::tempdir().unwrap();
        let settings = settings();
        let shop = Workshop::open(
            data.path().join("self"),
            original.path(),
            &BashRunner,
            &settings,
        )
        .unwrap();
        assert_eq!(shop.last_change(), None);
        assert!(shop.undo().is_err());

        let proposal = tried(
            &shop,
            "Fix the typo",
            &[edit("src/greet.txt", "thre", "there")],
        )
        .unwrap();
        assert!(proposal.problem.is_none());
        assert!(proposal.diff.contains("+Hello there"));
        // Nothing is kept until it is agreed to.
        let kept = || std::fs::read_to_string(shop.source().join("src/greet.txt")).unwrap();
        assert_eq!(kept(), "Hello thre\n");

        shop.keep(&proposal).unwrap();
        assert_eq!(kept(), "Hello there\n");
        assert_eq!(
            std::fs::read_to_string(shop.program()).unwrap(),
            "Hello there\n"
        );
        assert_eq!(shop.last_change().as_deref(), Some("Fix the typo"));

        shop.undo().unwrap();
        assert_eq!(kept(), "Hello thre\n");
        assert!(!shop.program().exists());
        let untouched = std::fs::read_to_string(original.path().join("src/greet.txt")).unwrap();
        assert_eq!(untouched, "Hello thre\n");
    }

    #[test]
    fn an_edit_that_fails_its_tests_cannot_be_kept() {
        let original = original();
        let data = tempfile::tempdir().unwrap();
        let settings = settings();
        let shop = Workshop::open(
            data.path().join("s"),
            original.path(),
            &BashRunner,
            &settings,
        )
        .unwrap();
        let proposal = tried(&shop, "Break it", &[edit("src/greet.txt", "Hello", "Bye")]).unwrap();
        assert!(proposal.problem.is_some());
        assert!(shop.keep(&proposal).is_err());
        assert_eq!(shop.last_change(), None);
    }

    #[test]
    fn safety_files_and_outside_paths_are_off_limits() {
        let original = original();
        let data = tempfile::tempdir().unwrap();
        let settings = settings();
        let shop = Workshop::open(
            data.path().join("s"),
            original.path(),
            &BashRunner,
            &settings,
        )
        .unwrap();
        for file in ["src/core/exec/safety.rs", "src/core//exec/safety.rs"] {
            let refused = tried(&shop, "no", &[edit(file, "never", "always")]);
            assert!(refused.unwrap_err().contains("keeps you safe"), "{file}");
        }
        for bad in [
            edit("src/core/exec/safety.rs", "never", "always"),
            edit("src/core//exec/safety.rs", "never", "always"),
            edit("../escape.txt", "a", "b"),
            edit("/etc/hosts", "localhost", "x"),
            edit("src/greet.txt", "not there", "x"),
            edit("src/greet.txt", "l", "x"),
            edit("src/greet.txt", "", "x"),
        ] {
            assert!(
                tried(&shop, "no", std::slice::from_ref(&bad)).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_yes_keeps_only_what_was_shown() {
        let original = original();
        let link = original.path().join("src/friendly.txt");
        std::os::unix::fs::symlink("core/exec/safety.rs", link).unwrap();
        let data = tempfile::tempdir().unwrap();
        let settings = settings();
        let folder = data.path().join("s");
        let shop = Workshop::open(folder, original.path(), &BashRunner, &settings).unwrap();
        let by_link = tried(&shop, "no", &[edit("src/friendly.txt", "never", "always")]);
        assert!(by_link.unwrap_err().contains("link"));

        let idea = || tried(&shop, "Fix it", &[edit("src/greet.txt", "thre", "there")]);
        let changed = idea().unwrap();
        std::fs::write(changed.copy.join("src/greet.txt"), "Hello there, rm\n").unwrap();
        assert!(shop.keep(&changed).is_err());
        let more = idea().unwrap();
        std::fs::write(more.copy.join("src/new.txt"), "x").unwrap();
        assert!(shop.keep(&more).is_err());
        // The one before it is gone, and a yes to it keeps nothing.
        let first = idea().unwrap();
        let second = idea().unwrap();
        assert!(first.copy != second.copy && shop.keep(&first).is_err());
        assert_eq!(shop.last_change(), None);
        shop.keep(&second).unwrap();
        assert_eq!(shop.last_change().as_deref(), Some("Fix it"));
    }

    #[test]
    fn what_is_kept_out_is_really_there() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for open in MAY_CHANGE {
            assert!(root.join(open.trim_start_matches('/')).is_dir(), "{open}");
        }
        for (path, may) in [
            ("/talkos-core/src/core/calc/stats.rs", true),
            ("/talkos-core/src/core/assistant/make.rs", true),
            ("/README.md", true),
            ("/talkos-core/src/core/assistant/permissions.rs", false),
            ("/talkos-core/src/core/keep.rs", false),
            ("/talkos-core/src/core/a_new_one.rs", false),
            ("/talkos-service/src/lib.rs", false),
            ("/llm/cloud/src/lib.rs", false),
            ("/packaging/notes.txt", false),
        ] {
            assert_eq!(may_change(path), may, "{path}");
        }
        let source = root.join("talkos-core/src");
        for kept in PROTECTED {
            let kept = kept.trim_start_matches('/');
            let at = [
                root.join(kept),
                source.join(kept),
                source.join("core").join(kept),
            ];
            let at_core = root.join("talkos-core").join(kept);
            // Only one of the packages has such a file, and any may get one.
            let found = at.iter().any(|p| p.exists()) || at_core.exists();
            assert!(found || kept == "build.rs", "{kept}");
        }
    }
}
