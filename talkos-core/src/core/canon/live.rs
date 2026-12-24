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
use crate::t;

/// How things are set up here, for the names in braces.
pub fn fill_in(text: &str, settings: &Settings) -> String {
    if !text.contains('{') {
        return text.to_string();
    }
    let on = |on: bool| if on { "on" } else { "off" }.to_string();
    let folders = &settings.files.indexed_folders;
    let model = match (settings.ai.mode, settings.cloud.model.as_str()) {
        (AiMode::Cloud, "") => "a cloud model".to_string(),
        (AiMode::Cloud, model) => t!(
            "live.in_the_cloud_or_without_it",
            model = model,
            model2 = settings.local.model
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
                AiMode::Local => t!("live.what_you_tell_me_stays_on").into(),
                _ => t!("live.you_turned_the_cloud_on_so").into(),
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
                t!("live.i_read_inside_files_only_in").into()
            } else {
                t!(
                    "live.i_read_inside_files_only_in_2",
                    folders = folders.join(", ")
                )
            },
        ),
        ("{screen}", on(settings.screen.look)),
        ("{terminal}", on(settings.terminal.watch)),
        ("{commands}", settings.terminal.keep.to_string()),
        (
            "{cloud_voice}",
            match (settings.voice.cloud, settings.voice.cloud_says_everything) {
                (false, _) => t!("live.the_cloud_voice_is_off_so"),
                (true, false) => {
                    t!("live.the_cloud_voice_is_on_openai")
                }
                (true, true) => t!("live.the_cloud_voice_is_on_openai_2"),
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
