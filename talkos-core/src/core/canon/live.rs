// ============================================================================
// File: talkos-core/src/core/canon/live.rs
// Module: Live values in canon answers
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Facts about how TalkOS works hold {names} for what depends on this
// computer: which model it uses, whether the microphone is on. They are
// filled in from the settings at the moment someone asks.
// ============================================================================

use crate::core::desktop::preferences;
use crate::core::settings::{AiMode, Settings};
use crate::core::stores;

/// How things are set up here, for the names in braces.
pub fn fill_in(text: &str, settings: &Settings) -> String {
    if !text.contains('{') {
        return text.to_string();
    }
    let on = |on: bool| if on { "on" } else { "off" }.to_string();
    let folders = &settings.files.indexed_folders;
    let model = match (settings.ai.mode, settings.cloud.model.as_str()) {
        (AiMode::Cloud, "") => "a cloud model".to_string(),
        (AiMode::Cloud, model) => format!(
            "{model} in the cloud, or without it with {}",
            settings.local.model
        ),
        _ => settings.local.model.clone(),
    };
    let holds: Vec<&str> = stores::STORES.iter().map(|s| s.holds).collect();
    let values = [
        ("{model}", model),
        (
            "{by_meaning}",
            match settings.local.embedding_model.as_str() {
                "" => String::new(),
                model => format!(", and by what they mean with a second small model, {model}"),
            },
        ),
        ("{stores}", holds.join("; ")),
        (
            "{leaves}",
            match settings.ai.mode {
                AiMode::Local => "What you tell me stays on this computer, and the model that \
                                  thinks for me runs here too."
                    .into(),
                _ => "You turned the cloud on, so questions can go to the service you picked, \
                      and \"what was sent\" shows every word. Everything I keep stays here."
                    .into(),
            },
        ),
        (
            "{mode}",
            match settings.ai.mode {
                AiMode::Local => "local only, so nothing goes to a cloud model",
                AiMode::Cloud => "cloud, so questions go to a model at the service you picked",
                AiMode::Auto => {
                    "automatic: the model here first, and the cloud only when it can't answer"
                }
            }
            .into(),
        ),
        (
            "{folders}",
            if folders.is_empty() {
                "I read inside files only in folders you allow, and so far that's none.".into()
            } else {
                format!("I read inside files only in {}.", folders.join(", "))
            },
        ),
        ("{screen}", on(settings.screen.look)),
        ("{terminal}", on(settings.terminal.watch)),
        ("{commands}", settings.terminal.keep.to_string()),
        (
            "{cloud_voice}",
            match (settings.voice.cloud, settings.voice.cloud_says_everything) {
                (false, _) => "The cloud voice is off, so what I say out loud stays here too.",
                (true, false) => {
                    "The cloud voice is on: OpenAI gets what I say out loud, but not what comes \
                     from your files, lists and chats."
                }
                (true, true) => "The cloud voice is on: OpenAI gets everything I say out loud.",
            }
            .into(),
        ),
        ("{mic}", on(settings.voice.listen)),
        ("{voice}", on(settings.voice.speak)),
        ("{loudness}", format!("{}%", settings.voice.volume)),
        (
            "{settings}",
            preferences::names().split(", ").count().to_string(),
        ),
        ("{version}", env!("CARGO_PKG_VERSION").into()),
    ];
    values.iter().fold(text.to_string(), |text, (name, value)| {
        text.replace(name, value)
    })
}
