//! The program that does the self test. Paco starts it beside the service.

use std::sync::Arc;

use talkos_core::core::assistant::gate::CloudModel;
use talkos_core::core::assistant::self_test::{Client, Models, Run, Which};
use talkos_core::core::keys::cloud_key;
use talkos_core::core::lang;
use talkos_core::core::semantic_search::meaning::Embedder;
use talkos_core::core::settings::Settings;
use talkos_llm_cloud::CloudClient;
use talkos_llm_ollama::{OllamaClient, OllamaEmbedder};

/// What it ends with, as programs say it.
pub fn run(which: Option<String>) -> i32 {
    let which = which.as_deref().and_then(Which::called);
    let went = which.ok_or("which model?".to_string()).and_then(work);
    match went {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("talkosd: {e}");
            1
        }
    }
}

fn work(which: Which) -> Result<(), String> {
    // What is needed of the person's is read here, and nothing after it.
    let theirs = Settings::load()?;
    let key = cloud_key().filter(|_| which == Which::Cloud);
    lang::follow(&theirs.language);
    let run = Run::begin(which, &theirs)?;
    run.go(models(theirs, which, key))
}

fn models(theirs: Settings, which: Which, key: Option<String>) -> Models {
    let local = theirs.local;
    let embedder = OllamaEmbedder::from_settings(&local);
    let cloud = CloudClient::from_settings(&theirs.cloud, key);
    let here = move || Arc::new(OllamaClient::from_settings(&local)) as Client;
    Models {
        here: (which == Which::Here).then(|| Box::new(here) as _),
        cloud: cloud.map(|cloud| Arc::new(cloud) as Arc<dyn CloudModel>),
        embedder: embedder.map(|model| Arc::new(model) as Arc<dyn Embedder>),
    }
}
