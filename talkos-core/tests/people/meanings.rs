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

/// Reads for the meaning, when a test runs with a real model. With the address
/// in MEANINGS instead, only the meanings are real, and there is no model.
pub fn embedder() -> Option<Arc<dyn talkos_core::core::semantic_search::meaning::Embedder>> {
    let place = std::env::var("REAL_MODEL").or_else(|_| std::env::var("MEANINGS"));
    Some(Arc::new(Meanings(place.ok()?)))
}

/// Texts with a word of the same group in them mean nearly the same. Each line
/// of the file is a group.
struct Groups(Vec<Vec<String>>);

impl talkos_core::core::semantic_search::meaning::Embedder for Groups {
    fn model(&self) -> &str {
        "groups"
    }

    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        const REST: usize = 509;
        let vector = |text: &String| {
            let low = text.to_lowercase();
            let mut all = vec![0.0; REST];
            // Two texts without a group have little to do with each other.
            let all_of_it: usize = low
                .bytes()
                .enumerate()
                .map(|(n, b)| n * usize::from(b))
                .sum();
            all[all_of_it % REST] = 1.0;
            for word in low.split(|c: char| !c.is_alphanumeric()) {
                let sum: usize = word.bytes().map(usize::from).sum();
                let sign = if sum.is_multiple_of(2) { 0.1 } else { -0.1 };
                all[(sum * 31 + word.len()) % REST] += sign;
            }
            let has = |group: &Vec<String>| group.iter().any(|word| low.contains(word));
            all.extend(
                self.0
                    .iter()
                    .map(|group| if has(group) { 3.0 } else { 0.0 }),
            );
            all
        };
        Ok(texts.iter().map(vector).collect())
    }
}

/// For a test without a model that says itself what means the same.
#[allow(dead_code)]
pub fn by_groups(
    file: &std::path::Path,
) -> Option<Arc<dyn talkos_core::core::semantic_search::meaning::Embedder>> {
    let text = std::fs::read_to_string(file).ok()?;
    let groups = text.lines().map(|line| {
        let words = line.split_whitespace().map(str::to_string);
        words.collect()
    });
    Some(Arc::new(Groups(groups.collect())))
}
