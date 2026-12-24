//! Reading for the meaning, with the real model.

use std::sync::Arc;
use std::time::Duration;

struct Meanings(String);

impl talkos_core::core::semantic_search::meaning::Embedder for Meanings {
    fn model(&self) -> &str {
        "nomic-embed-text"
    }

    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        let body = serde_json::json!({ "model": self.model(), "input": texts, "keep_alive": "1h" });
        let answer: serde_json::Value = reqwest::blocking::Client::new()
            .post(format!("{}/api/embed", self.0))
            .timeout(Duration::from_secs(120))
            .json(&body)
            .send()
            .and_then(|answer| answer.json())
            .map_err(|e| e.to_string())?;
        serde_json::from_value(answer["embeddings"].clone()).map_err(|e| e.to_string())
    }
}

/// Reads for the meaning, when a test runs with a real model.
pub fn embedder() -> Option<Arc<dyn talkos_core::core::semantic_search::meaning::Embedder>> {
    Some(Arc::new(Meanings(std::env::var("REAL_MODEL").ok()?)))
}
