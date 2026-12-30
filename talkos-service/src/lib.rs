//! The TalkOS service: one assistant for the whole desktop, and the ways to
//! talk to it.

pub mod client;
mod closes;
mod corner;
pub mod deleting;
pub mod exporting;
mod looked_at;
pub mod off_disk;
mod on_air;
pub mod protocol;
mod ring;
pub mod self_test;
pub mod server;
pub mod setup;
pub mod terminal;
pub mod who;

use std::path::PathBuf;
use std::sync::Arc;

use talkos_core::core::assistant::gate::{CloudModel, Gate};
use talkos_core::core::assistant::get_model::Places;
use talkos_core::core::todos::Todos;

use talkos_core::core::assistant::playing::{self, Shelf};
use talkos_core::core::assistant::setups::Setups;
use talkos_core::core::assistant::{Assistant, Parts};
use talkos_core::core::capture::RuntimeLogCapture;
use talkos_core::core::desktop::{self, apps, panels};
use talkos_core::core::exec::always::Always;
use talkos_core::core::exec::copies::Copies;
use talkos_core::core::exec::journal::Journal;
use talkos_core::core::exec::preflight::ThisComputer;
use talkos_core::core::exec::runner::BashRunner;
use talkos_core::core::exec::situation::Situation;
use talkos_core::core::files::index::FileIndex;
use talkos_core::core::keys::cloud_key;
use talkos_core::core::memory::MemoryCache;
use talkos_core::core::paths;
use talkos_core::core::semantic_search::meaning::Embedder;
use talkos_core::core::settings::{CloudSettings, Settings};
use talkos_core::core::stores;
use talkos_core::core::system_record::SystemRecord;
use talkos_core::core::undo::UndoLog;
use talkos_llm_cloud::CloudClient;
use talkos_llm_ollama::{OllamaClient, OllamaEmbedder};

/// Where the package puts a copy of the source, for TalkOS to read itself.
const INSTALLED_SOURCE: &str = "/usr/share/talkos/source";

/// TalkOS's own source on this computer.
pub fn source_code() -> Option<PathBuf> {
    let named = std::env::var_os("TALKOS_REPO_ROOT").map(PathBuf::from);
    [
        // The copy with its own changes, once there is one.
        Some(stores::at("self").join("source")),
        named,
        Some(PathBuf::from(INSTALLED_SOURCE)),
    ]
    .into_iter()
    .flatten()
    .find(|folder| folder.join("Cargo.toml").is_file())
}

/// Put the real assistant together: real commands, real files, real models.
pub fn assistant() -> Result<Assistant, String> {
    paths::create_private_dir(&paths::data_dir())
        .map_err(|e| format!("cannot use {}: {e}", paths::data_dir().display()))?;
    let settings = Settings::load()?;
    talkos_core::core::lang::follow(&settings.language);
    let source = source_code();
    if let Some(folder) = &source {
        // The code index resolves paths against this. Set before any thread
        // that reads the environment exists.
        std::env::set_var("TALKOS_REPO_ROOT", folder);
    }
    let cloud_from = |settings: &CloudSettings, key: Option<String>| {
        CloudClient::from_settings(settings, key)
            .map(|client| Arc::new(client) as Arc<dyn CloudModel>)
    };
    let cloud = cloud_from(&settings.cloud, cloud_key());
    if cloud.is_some() {
        // Known before the first question goes out, so none has to wait.
        talkos_core::core::assistant::stays_here::get_ready();
    }
    let embedder = OllamaEmbedder::from_settings(&settings.local)
        .map(|model| Arc::new(model) as Arc<dyn Embedder>);
    let local = Arc::new(OllamaClient::from_settings(&settings.local));
    let parts = Parts {
        home: paths::home_dir(),
        runner: Arc::new(BashRunner),
        desktop: desktop::detect(),
        apps: Box::new(apps::installed),
        panels: Box::new(panels::installed),
        memory: MemoryCache::new().map_err(|e| e.to_string())?,
        journal: Journal::default(),
        undo: UndoLog::at(stores::at("undo.json")),
        copies: {
            let copies = Copies::at(stores::at("copies"));
            copies.tidy();
            copies
        },
        setups: Setups::at(stores::at("setups.json")),
        shelf: Shelf::at(stores::at("media.json")),
        drives: Box::new(playing::connected_places),
        timers: talkos_core::core::timers::Timers::default(),
        system: SystemRecord::open_default(&paths::home_dir()),
        todos: {
            let todos = Todos::default();
            if let Err(e) = todos.bring_in(&stores::at("schedules.json")) {
                eprintln!("the plans from before stay in their file: {e}");
            }
            todos
        },
        always: Always::at(stores::at("always.json")),
        episodes_from: talkos_core::core::assistant::episodes::SITE.to_string(),
        // For a try with a site on this computer, and for no other one: the
        // key goes there.
        searches_at: std::env::var("TALKOS_SEARCHES_AT")
            .ok()
            .filter(|at| talkos_core::core::web_page::is_this_computer(at)),
        reads_pages: true,
        reads_from: talkos_core::core::encyclopedia::SITE.to_string(),
        pictures_from: talkos_core::core::picture_site::SITE.to_string(),
        pictures_second: talkos_core::core::picture_site::SECOND_SITE.to_string(),
        looked_up: talkos_core::core::assistant::looked_up::LookedUp::at(stores::at(
            "looked_up.json",
        )),
        manuals: talkos_core::core::assistant::in_manuals::Manuals::usual(),
        models_from: Places::usual(&paths::home_dir(), &settings.local),
        gate: Gate::default(),
        cloud_from: Box::new(cloud_from),
        voice_endpoint: None,
        files: FileIndex::open_default().ok(),
        embedder,
        source_code: source,
        log: RuntimeLogCapture::new(),
        situation: Box::new(Situation::now),
        world: Box::new(ThisComputer),
    };
    Ok(Assistant::new(settings, parts).with_models(Some(local), cloud))
}
