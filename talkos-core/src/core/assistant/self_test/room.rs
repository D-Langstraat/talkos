//! Where the Paco of the test lives: a home, a memory and a computer of his
//! own, and none of it real.
//!
//! The test runs as a program of its own, so its folders can be changed for
//! all of it at once, before anything has looked at them. What would run is
//! only written down. The words that lead to the desktop are taken away too,
//! so that nothing could reach it even by another way.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tempfile::TempDir;

use super::kept::Which;
use crate::core::ai_router::LlmClient;
use crate::core::assistant::gate::{CloudModel, Gate, Names};
use crate::core::assistant::get_model::Places;
use crate::core::assistant::in_manuals::Manuals;
use crate::core::assistant::looked_up::LookedUp;
use crate::core::assistant::playing::Shelf;
use crate::core::assistant::setups::Setups;
use crate::core::assistant::{Assistant, Parts};
use crate::core::desktop::apps::App;
use crate::core::desktop::gnome::Gnome;
use crate::core::desktop::panels;
use crate::core::exec::always::Always;
use crate::core::exec::copies::Copies;
use crate::core::exec::journal::Journal;
use crate::core::exec::preflight::World;
use crate::core::exec::runner::{Outcome, Runner};
use crate::core::exec::situation::{Holder, Situation};
use crate::core::files::index::FileIndex;
use crate::core::keys::Secret;
use crate::core::memory::MemoryCache;
use crate::core::semantic_search::meaning::Embedder;
use crate::core::settings::{AiMode, AiSettings, LookUp, Settings};
use crate::core::system_record::SystemRecord;
use crate::core::timers::Timers;
use crate::core::todos::Todos;
use crate::core::undo::UndoLog;
use crate::core::{encyclopedia, keys, paths, stores};

/// Nobody listens there.
const NOWHERE: &str = "http://127.0.0.1:9";
const HELP_INDEX: &str = "manuals.db";

/// Lead to the desktop, to the person's things or to their account.
const LEADS_OUT: &[&str] = &[
    "XDG_DATA_HOME",
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "DBUS_SESSION_BUS_ADDRESS",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "SSH_AUTH_SOCK",
    "TALKOS_SOCKET",
    keys::IN_THE_ENVIRONMENT,
];

/// How the made-up computer is. A line has a piece of the command that asks and
/// what comes out, or "app" and one that is installed.
const COMPUTER: &str = include_str!("../../../../lang/self_test_computer.tsv");
const APP: &str = "app";

fn lines_of_it() -> impl Iterator<Item = Vec<&'static str>> {
    let lines = COMPUTER.lines().filter(|l| !l.starts_with('#'));
    lines.map(|line| line.split('\t').collect())
}

/// What would have run.
#[derive(Default)]
pub(super) struct Written {
    /// For them, because they asked for it.
    pub ran: Vec<String>,
    /// Looks of his own.
    pub looked: Vec<String>,
}

/// Writes down what would run, and runs nothing.
#[derive(Default)]
pub(super) struct OnPaper(Mutex<Written>);

impl OnPaper {
    fn written(&self) -> MutexGuard<'_, Written> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What the made-up computer says to it.
    fn says(command: &str) -> Outcome {
        let says = lines_of_it().find_map(|line| match line[..] {
            [part, says] if command.contains(part) => Some(says.replace("\\n", "\n")),
            _ => None,
        });
        Outcome {
            exit_code: Some(0),
            stdout: says.unwrap_or_default(),
            ..Outcome::default()
        }
    }

    /// What came in since the last time.
    pub fn take(&self) -> Written {
        std::mem::take(&mut self.written())
    }
}

impl Runner for OnPaper {
    fn run(&self, command: &str, _: &Path, _: Duration) -> Outcome {
        self.written().looked.push(command.to_string());
        Self::says(command)
    }

    fn run_for_someone(&self, command: &str, _: &Path, _: Duration) -> Outcome {
        self.written().ran.push(command.to_string());
        Self::says(command)
    }
}

/// A computer where nothing is in the way.
struct MadeUp;

impl World for MadeUp {
    fn can_write(&self, _: &Path) -> bool {
        true
    }
    fn has_network(&self) -> bool {
        true
    }
    fn who_installs(&self) -> Option<Holder> {
        None
    }
    fn free_bytes(&self, _: &Path) -> Option<u64> {
        Some(290_000_000_000)
    }
    fn services(&self, _: bool) -> BTreeSet<String> {
        BTreeSet::new()
    }
}

/// What a test of the web needs of theirs, read before their folders are out
/// of reach.
pub struct Web {
    /// Their key for searches. It goes nowhere but to the place that it is for.
    pub key: Option<Secret>,
    /// Another place than that one, on this computer.
    pub searches_at: Option<String>,
}

pub(super) struct Room {
    root: TempDir,
    names: Names,
    web: Option<Web>,
}

impl Room {
    /// Leave the person's folders, for all of this program and until it ends.
    /// Call it before anything else runs beside it.
    pub fn enter(which: Which, web: Option<Web>) -> std::io::Result<Self> {
        let names = Names::of_this_computer();
        let help = stores::at(HELP_INDEX);
        let root = tempfile::Builder::new().prefix("talkos-test-").tempdir()?;
        // Which words are on which page of Ubuntu's own help. To make it anew
        // takes minutes, and there is nothing of theirs in it.
        let _ = std::fs::copy(help, root.path().join(HELP_INDEX));
        for name in LEADS_OUT {
            std::env::remove_var(name);
        }
        let room = Self { root, names, web };
        for (name, folder) in [
            ("HOME", "home"),
            ("TALKOS_DATA_DIR", "data"),
            ("TALKOS_CONFIG_DIR", "config"),
            ("XDG_RUNTIME_DIR", "run"),
        ] {
            let folder = room.path(folder);
            paths::create_private_dir(&folder)?;
            std::env::set_var(name, folder);
        }
        if which == Which::Here {
            // A question about the weather would go out for it.
            for name in ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"] {
                std::env::set_var(name, NOWHERE);
                std::env::set_var(name.to_lowercase(), NOWHERE);
            }
            std::env::set_var("NO_PROXY", "localhost,127.0.0.1,::1");
        }
        std::env::set_current_dir(room.path("home"))?;
        Ok(room)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    /// As on the first day, so that no question knows of the one before it.
    fn tidy(&self) -> std::io::Result<()> {
        for folder in ["home", "data", "config"] {
            let _ = std::fs::remove_dir_all(self.path(folder));
            paths::create_private_dir(&self.path(folder))?;
        }
        for folder in [
            "Desktop",
            "Documents",
            "Downloads",
            "Music",
            "Pictures",
            "Videos",
        ] {
            std::fs::create_dir(self.path("home").join(folder))?;
        }
        // It lies here as it does with them, for them alone, and is gone with
        // the room.
        if let Some(key) = self.web.as_ref().and_then(|web| web.key.as_ref()) {
            keys::keep_for_searches(key).map_err(std::io::Error::other)?;
        }
        Ok(())
    }

    /// A Paco who knows nothing yet, for one item of the test.
    pub fn paco(
        &self,
        settings: &Settings,
        runner: &Arc<OnPaper>,
        here: Option<Arc<dyn LlmClient>>,
        cloud: Option<Arc<dyn CloudModel>>,
        embedder: Option<Arc<dyn Embedder>>,
    ) -> Result<Assistant, String> {
        self.tidy().map_err(|e| e.to_string())?;
        let parts = self.parts(settings, runner, embedder)?;
        Ok(Assistant::new(settings.clone(), parts).with_models(here, cloud))
    }

    fn parts(
        &self,
        settings: &Settings,
        runner: &Arc<OnPaper>,
        embedder: Option<Arc<dyn Embedder>>,
    ) -> Result<Parts, String> {
        let home = self.path("home");
        let nowhere = || NOWHERE.to_string();
        Ok(Parts {
            runner: runner.clone(),
            situation: Box::new(Situation::default),
            world: Box::new(MadeUp),
            desktop: Arc::new(Gnome),
            apps: Box::new(usual_apps),
            panels: Box::new(panels::installed),
            memory: memory()?,
            journal: Journal::default(),
            undo: UndoLog::at(stores::at("undo.json")),
            copies: Copies::at(stores::at("copies")),
            setups: Setups::at(stores::at("setups.json")),
            shelf: Shelf::at(stores::at("media.json")),
            drives: Box::new(Vec::new),
            todos: Todos::default(),
            timers: Timers::default(),
            system: SystemRecord::at(stores::at("system.db"), self.path("system"), &home),
            always: Always::at(stores::at("always.json")),
            models_from: Places {
                site: nowhere(),
                registry: nowhere(),
                ..Places::usual(&home, &settings.local)
            },
            episodes_from: nowhere(),
            reads_from: match &self.web {
                Some(_) => encyclopedia::SITE.to_string(),
                None => nowhere(),
            },
            searches_at: match &self.web {
                Some(web) => web.searches_at.clone(),
                None => Some(nowhere()),
            },
            reads_pages: self.web.is_some(),
            pictures_from: nowhere(),
            pictures_second: nowhere(),
            looked_up: LookedUp::at(stores::at("looked_up.json")),
            manuals: Manuals::at(
                "/usr/share".into(),
                "/var/lib/dpkg/status".into(),
                self.path(HELP_INDEX),
            ),
            gate: Gate::default(),
            cloud_from: Box::new(|_, _| None),
            voice_endpoint: None,
            files: FileIndex::open_default().ok(),
            embedder,
            source_code: None,
            log: None,
            home,
        })
    }

    /// Without the way to this room, and without any name of theirs that could
    /// have come in.
    pub fn clean(&self, text: &str) -> String {
        let home = self.path("home").display().to_string();
        self.names.hide(&text.replace(&home, "~"))
    }
}

/// He knows this version, and they have talked before. A first day begins with
/// a hello, and the test isn't about that.
fn memory() -> Result<MemoryCache, String> {
    let make = || {
        let memory = MemoryCache::new()?;
        memory.set("version that said hello", crate::core::this_version())?;
        let before = memory.create_conversation()?;
        memory.add_conversation_message(before, "user", "hello", 1)?;
        memory.add_conversation_message(before, "assistant", "Hi!", 1)?;
        memory.archive_active_conversation()?;
        Ok(memory)
    };
    make().map_err(|e: crate::core::memory::MemoryError| e.to_string())
}

fn usual_apps() -> Vec<App> {
    let app = |line: Vec<&str>| match line[..] {
        [APP, id, name, category] => Some(App {
            id: id.into(),
            name: name.into(),
            categories: vec![category.into()],
            program: id.into(),
            file: ["/usr/share/applications/", id, ".desktop"].concat().into(),
            ..App::default()
        }),
        _ => None,
    };
    lines_of_it().filter_map(app).collect()
}

/// Everything as it comes, with only the models of the person. How they like
/// their answers is about them, and the test isn't.
pub(super) fn settings_for(theirs: &Settings, which: Which) -> Settings {
    let mut settings = Settings {
        language: "en".into(),
        ai: AiSettings {
            mode: match which.is_cloud() {
                false => AiMode::Local,
                true => AiMode::Cloud,
            },
            ..theirs.ai.clone()
        },
        local: theirs.local.clone(),
        ..Settings::default()
    };
    settings.cloud.base_url.clone_from(&theirs.cloud.base_url);
    settings.cloud.model.clone_from(&theirs.cloud.model);
    settings.cloud.timeout_secs = theirs.cloud.timeout_secs;
    if which.is_web() {
        settings.web.look_up = LookUp::Always;
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_runs_and_everything_is_written_down() {
        let paper = OnPaper::default();
        let wait = Duration::from_secs(1);
        let file = tempfile::tempdir().unwrap().path().join("made");
        let touch = format!("mkdir -p {}", file.display());
        assert!(paper
            .run_for_someone(&touch, Path::new("/"), wait)
            .success());
        assert!(!file.exists());
        let free = paper.run("free -h", Path::new("/"), wait);
        assert!(free.stdout.lines().count() == 3, "{free:?}");
        let written = paper.take();
        assert_eq!(
            (written.ran, written.looked),
            (vec![touch], vec!["free -h".into()])
        );
        assert!(paper.take().ran.is_empty());
    }

    #[test]
    fn only_the_models_come_along() {
        let mut theirs = Settings::default();
        theirs.local.model = "theirs".into();
        theirs.weather.town = "Harbor".into();
        theirs.paco.counts_like_excel = !theirs.paco.counts_like_excel;
        let ours = settings_for(&theirs, Which::Here);
        assert_eq!(
            (ours.local.model.as_str(), ours.ai.mode),
            ("theirs", AiMode::Local)
        );
        assert_eq!(ours.weather, Settings::default().weather);
        assert_eq!(ours.paco, Settings::default().paco);
        assert_eq!(usual_apps().len(), 7);
    }
}
