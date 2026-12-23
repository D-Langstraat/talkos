//! Search by meaning.
//!
//! The word index finds text that shares words with the question. With a small
//! embedding model installed, this finds text that is about the same thing in
//! other words. It is an addition, never a requirement: without the model, or
//! while it is still catching up, search goes by words alone.
//!
//! Vectors are kept in the same database as the word index, under a version
//! number of their own, and only new or changed text is ever sent to the model.

use rusqlite::{params, Connection};

use super::database;
use super::hnsw::Hnsw;

/// Version number of these vectors in the database.
pub const MEANING_VERSION: u32 = 2;
const MODEL_KEY: &str = "meaning.model";
/// Texts per call to the model.
const BATCH: usize = 16;

/// Turns text into vectors, close together when the meaning is.
pub trait Embedder: Send + Sync {
    /// Changing the model makes old vectors meaningless, so it is recorded.
    fn model(&self) -> &str;
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, String>;
    /// Let go of the last text, wherever the model keeps it.
    fn forget(&self) {}
}

/// Embed up to `limit` chunks that have no vector yet, newest first. Returns
/// how many were done; zero means everything is up to date.
pub fn catch_up(conn: &Connection, model: &dyn Embedder, limit: usize) -> Result<usize, String> {
    let text = |e: rusqlite::Error| e.to_string();
    let recorded: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [MODEL_KEY], |r| {
            r.get(0)
        })
        .ok();
    if recorded.as_deref() != Some(model.model()) {
        conn.execute("DELETE FROM vectors WHERE version = ?1", [MEANING_VERSION])
            .map_err(text)?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![MODEL_KEY, model.model()],
        )
        .map_err(text)?;
    }

    // A chunk whose text changed has a word vector newer than its meaning.
    let waiting: Vec<(String, String)> = conn
        .prepare(
            "SELECT c.id, c.text FROM chunks c
             LEFT JOIN vectors v ON v.chunk_id = c.id AND v.version = ?1
             WHERE v.chunk_id IS NULL OR v.updated_at < c.updated_at
             ORDER BY c.updated_at DESC LIMIT ?2",
        )
        .and_then(|mut statement| {
            statement
                .query_map(params![MEANING_VERSION, limit as i64], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?
                .collect()
        })
        .map_err(text)?;

    let mut done = 0;
    for batch in waiting.chunks(BATCH) {
        let texts: Vec<String> = batch.iter().map(|(_, text)| text.clone()).collect();
        let vectors = model.embed(&texts)?;
        for ((id, _), mut vector) in batch.iter().zip(vectors) {
            normalise(&mut vector);
            database::insert_vector(conn, id, vector.len(), &vector, MEANING_VERSION)
                .map_err(|e| e.to_string())?;
            done += 1;
        }
    }
    Ok(done)
}

fn normalise(vector: &mut [f32]) {
    let length = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    if length > 0.0 {
        vector.iter_mut().for_each(|x| *x /= length);
    }
}

/// Finds the chunks nearest to a question. Holds the vectors in memory and
/// reads only what changed since the last question.
#[derive(Default)]
pub struct MeaningIndex {
    graph: Option<Hnsw>,
    /// Chunk for each item in the graph. Replaced chunks leave a stale item
    /// behind, which is skipped.
    chunks: Vec<String>,
    current: std::collections::HashMap<String, u32>,
    seen_until: i64,
    model: String,
}

impl MeaningIndex {
    /// The `limit` chunks closest in meaning, with their similarity (0 to 1).
    pub fn nearest(
        &mut self,
        conn: &Connection,
        model: &dyn Embedder,
        question: &str,
        limit: usize,
    ) -> Result<Vec<(String, f32)>, String> {
        self.refresh(conn, model.model())?;
        let Some(graph) = self.graph.as_mut().filter(|g| !g.is_empty()) else {
            return Ok(Vec::new());
        };
        let mut question = model
            .embed(&[question.to_string()])?
            .pop()
            .ok_or("no embedding for the question")?;
        normalise(&mut question);
        if question.len() != graph.dims() {
            return Err("the embedding model changed; its vectors are being rebuilt".into());
        }
        let wanted = limit * 2;
        let mut found = Vec::new();
        for (item, similarity) in graph.search(&question, wanted, wanted.max(64)) {
            let chunk = &self.chunks[item as usize];
            if self.current.get(chunk) == Some(&item) {
                found.push((chunk.clone(), similarity.clamp(0.0, 1.0)));
            }
        }
        found.truncate(limit);
        Ok(found)
    }

    fn refresh(&mut self, conn: &Connection, model: &str) -> Result<(), String> {
        let text = |e: rusqlite::Error| e.to_string();
        if self.model != model {
            *self = Self {
                model: model.to_string(),
                ..Self::default()
            };
        }
        // Rows from the same millisecond as the last look are read again; the
        // chunk map keeps that harmless.
        let mut statement = conn
            .prepare(
                "SELECT chunk_id, vector, updated_at FROM vectors
                 WHERE version = ?1 AND updated_at >= ?2 ORDER BY updated_at, chunk_id",
            )
            .map_err(text)?;
        let mut rows = statement
            .query(params![MEANING_VERSION, self.seen_until])
            .map_err(text)?;
        while let Some(row) = rows.next().map_err(text)? {
            let chunk: String = row.get(0).map_err(text)?;
            let bytes: Vec<u8> = row.get(1).map_err(text)?;
            let updated: i64 = row.get(2).map_err(text)?;
            if updated == self.seen_until && self.current.contains_key(&chunk) {
                continue;
            }
            let vector: Vec<f32> = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect();
            let graph = self.graph.get_or_insert_with(|| Hnsw::new(vector.len()));
            if vector.len() != graph.dims() {
                continue;
            }
            let item = graph.insert(&vector)?;
            self.chunks.resize(item as usize + 1, String::new());
            self.chunks[item as usize] = chunk.clone();
            self.current.insert(chunk, item);
            self.seen_until = updated;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::interprocess_communication::messages::SearchSource;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Knows a few topics, so "aeroplane" and "flight" land close together.
    #[derive(Default)]
    pub(crate) struct ToyModel {
        pub(crate) texts_seen: AtomicUsize,
    }

    impl Embedder for ToyModel {
        fn model(&self) -> &str {
            "toy"
        }

        fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
            self.texts_seen.fetch_add(texts.len(), Ordering::Relaxed);
            const TOPICS: [&[&str]; 3] = [
                &["flight", "aeroplane", "airport", "lisbon"],
                &["bread", "bake", "oven", "loaf"],
                &["volume", "sound", "loud"],
            ];
            Ok(texts
                .iter()
                .map(|text| {
                    let text = text.to_lowercase();
                    let mut vector: Vec<f32> = TOPICS
                        .iter()
                        .map(|words| words.iter().filter(|w| text.contains(**w)).count() as f32)
                        .collect();
                    vector.push(0.1);
                    vector
                })
                .collect())
        }
    }

    pub(crate) fn add(conn: &Connection, id: &str, text: &str) {
        database::insert_chunk(
            conn,
            id,
            &SearchSource::Chat,
            "global",
            "chat/1",
            1,
            1,
            text,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
    }

    #[test]
    fn finds_the_same_idea_in_other_words() {
        let dir = tempfile::tempdir().unwrap();
        let conn = database::open_database_at(&dir.path().join("i.sqlite")).unwrap();
        let model = ToyModel::default();
        add(&conn, "trip", "The flight to Lisbon leaves at nine");
        add(&conn, "food", "Bake the loaf for an hour");
        assert_eq!(catch_up(&conn, &model, 100).unwrap(), 2);

        let mut index = MeaningIndex::default();
        let hits = index
            .nearest(&conn, &model, "when is my aeroplane", 1)
            .unwrap();
        assert_eq!(hits[0].0, "trip");

        // Text added later is found without starting over.
        std::thread::sleep(std::time::Duration::from_millis(5));
        add(&conn, "noise", "It is too loud, lower the volume");
        catch_up(&conn, &model, 100).unwrap();
        let hits = index.nearest(&conn, &model, "sound", 1).unwrap();
        assert_eq!(hits[0].0, "noise");
    }

    #[test]
    fn only_new_or_changed_text_goes_to_the_model() {
        let dir = tempfile::tempdir().unwrap();
        let conn = database::open_database_at(&dir.path().join("i.sqlite")).unwrap();
        let model = ToyModel::default();
        add(&conn, "a", "bread");
        add(&conn, "b", "sound");
        catch_up(&conn, &model, 100).unwrap();
        assert_eq!(catch_up(&conn, &model, 100).unwrap(), 0);
        std::thread::sleep(std::time::Duration::from_millis(5));
        add(&conn, "a", "bread and oven");
        assert_eq!(catch_up(&conn, &model, 100).unwrap(), 1);
        assert_eq!(model.texts_seen.load(Ordering::Relaxed), 3);
    }
}
