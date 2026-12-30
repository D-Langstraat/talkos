// ============================================================================
// File: talkos-core/src/core/semantic_search/meaning.rs
// Module: Search by Meaning
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The word index finds text that shares words with the question. With a small
// embedding model installed, this finds text that is about the same thing in
// other words. It is an addition, never a requirement: without the model, or
// while it is still catching up, search goes by words alone.
//
// There are two steps. `catch_up` makes the vectors in quiet moments and saves
// them. `MeaningIndex` keeps them in memory and answers questions.
//
//   - The vectors are in the same database as the word index, under a version
//     number of their own.
//   - Only a chunk that is new, or was saved again after its vector was made,
//     is sent to the model.
//   - A vector says something only next to others of the same model. With
//     another model, all of them are made anew.
// ============================================================================

use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};

use super::database;
use super::hnsw::Hnsw;
use super::packed::Packed;
use crate::interprocess_communication::messages::SearchSource;

/// Version number of these vectors in the database.
pub const MEANING_VERSION: u32 = 2;
// The name under which the table `meta` holds the model of the vectors.
const MODEL_KEY: &str = "meaning.model";
/// Texts per call to the model.
const BATCH: usize = 16;
/// The chunks that still need a vector: those without one, and those that were
/// saved after their vector was made.
const WAITING: &str = "FROM chunks c
    LEFT JOIN vectors v ON v.chunk_id = c.id AND v.version = ?1
    WHERE v.chunk_id IS NULL OR v.updated_at < c.updated_at";

/// Turns text into vectors, close together when the meaning is.
pub trait Embedder: Send + Sync {
    /// Changing the model makes old vectors meaningless, so it is recorded.
    fn model(&self) -> &str;
    /// Returns one vector for each text, in the same order.
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, String>;
    /// Let go of the last text, wherever the model keeps it.
    fn forget(&self) {}
}

// ============================================================================
// Public API: Making the Vectors
// ============================================================================

/// Makes vectors for up to `limit` chunks that need one: chats before anything
/// else, and the newest first.
///
/// Returns how many were made; zero means that nothing was waiting. If the
/// model fails in between, the caller gets the error, and the vectors made
/// until then stay.
pub fn catch_up(conn: &Connection, model: &dyn Embedder, limit: usize) -> Result<usize, String> {
    let text = |e: rusqlite::Error| e.to_string();
    let recorded: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [MODEL_KEY], |r| {
            r.get(0)
        })
        .ok();
    // Another model than last time: its vectors can not be compared with the
    // old ones, so those go.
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

    let waiting: Vec<(String, String)> = conn
        .prepare(&format!(
            "SELECT c.id, c.text {WAITING} ORDER BY c.source NOT IN ('chat', 'chat_summary'), \
                 c.updated_at DESC LIMIT ?2"
        ))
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

/// Scales a vector to a length of one, so that a dot product is the cosine
/// similarity. A vector of zeros stays as it is.
pub(crate) fn normalise(vector: &mut [f32]) {
    let length = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    if length > 0.0 {
        vector.iter_mut().for_each(|x| *x /= length);
    }
}

// ============================================================================
// Internal Helpers: The Graph
// ============================================================================

/// The vectors of one kind of text, linked by nearness.
struct Graph {
    links: Hnsw,
    /// Chunk for each item in the graph. Replaced chunks leave a stale item
    /// behind, which is skipped.
    chunks: Vec<String>,
    /// The item that holds the newest vector of each chunk.
    current: HashMap<String, u32>,
}

impl Graph {
    /// Builds the graph anew once most of it is left over from what was replaced
    /// or deleted. Such items take up room, and they stand in the way of the rest.
    fn make_small(&mut self) {
        if self.chunks.len() < 2 * self.current.len() + 64 {
            return;
        }
        let mut links = Hnsw::new(self.links.dims());
        let (mut chunks, mut current) = (Vec::new(), HashMap::new());
        for (items, vector) in self.links.vectors() {
            for item in items {
                let chunk = &self.chunks[*item as usize];
                // Another item, or none, stands for this chunk by now, so this
                // one is a leftover.
                if self.current.get(chunk) != Some(item) {
                    continue;
                }
                if let Ok(new) = links.insert(&vector) {
                    chunks.resize(new as usize + 1, String::new());
                    chunks[new as usize].clone_from(chunk);
                    current.insert(chunk.clone(), new);
                }
            }
        }
        self.current = current;
        (self.links, self.chunks) = (links, chunks);
    }

    /// Returns the `limit` nearest chunks with their similarity, from 0 to 1,
    /// the best first.
    fn nearest(&mut self, to: &[f32], limit: usize) -> Vec<(String, f32)> {
        // Leftovers can be among the nearest, so twice as many are asked for.
        let wanted = limit * 2;
        let found = self.links.search(to, wanted, wanted.max(64));
        found
            .into_iter()
            .filter(|(item, _)| self.current.get(&self.chunks[*item as usize]) == Some(item))
            .take(limit)
            .map(|(item, near)| (self.chunks[item as usize].clone(), near.clamp(0.0, 1.0)))
            .collect()
    }
}

// ============================================================================
// Public API: Asking
// ============================================================================

/// Finds the chunks nearest to a question. Holds the vectors in memory and
/// reads only what changed since the last question.
///
/// Every kind of text has a graph of its own. In one for everything, a question
/// about a chat can have its nearest places taken by something else that is
/// kept here, like the source code, and then no chat is left.
#[derive(Default)]
pub struct MeaningIndex {
    graphs: HashMap<String, Graph>,
    seen_until: i64,
    model: String,
}

/// How searching by meaning is doing, counted and tried just now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Health {
    /// How many texts have a vector in memory.
    pub texts: usize,
    /// Written, and not yet turned into a vector.
    pub waiting: usize,
    /// Questions for which the graph was compared with looking at everything,
    /// and how many of the nearest it found.
    pub tried: usize,
    pub nearest: usize,
    pub found: usize,
}

impl MeaningIndex {
    /// Returns the question as a vector, and brings the vectors in memory up to
    /// date first.
    ///
    /// The caller gets an error when the model fails, or when it is another one
    /// than the one that made the vectors.
    pub fn read(
        &mut self,
        conn: &Connection,
        model: &dyn Embedder,
        question: &str,
    ) -> Result<Vec<f32>, String> {
        self.refresh(conn, model.model())?;
        let mut question = model
            .embed(&[question.to_string()])?
            .pop()
            .ok_or("no embedding for the question")?;
        normalise(&mut question);
        let other = |graph: &Graph| graph.links.dims() != question.len();
        if self.graphs.values().any(other) {
            return Err("the embedding model changed; its vectors are being rebuilt".into());
        }
        Ok(question)
    }

    /// Returns the `limit` chunks closest in meaning to a question from `read`,
    /// with their similarity (0 to 1), the closest first.
    ///
    /// Only the kinds of text in `sources` count, or all when none are named.
    pub fn nearest(
        &mut self,
        question: &[f32],
        sources: &[SearchSource],
        limit: usize,
    ) -> Vec<(String, f32)> {
        let mut found: Vec<(String, f32)> = self
            .graphs
            .iter_mut()
            .filter(|(of, _)| sources.is_empty() || sources.iter().any(|s| s.db_str() == **of))
            .flat_map(|(_, graph)| graph.nearest(question, limit))
            .collect();
        found.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        found.truncate(limit);
        found
    }

    /// Checks how much the shortcut through the graph misses.
    ///
    /// The texts themselves are the questions: about `tries` of them, spread over
    /// all there are. Each is asked for its five nearest twice, once with the graph
    /// and once by comparing with everything.
    pub fn health(
        &mut self,
        conn: &Connection,
        model: &str,
        tries: usize,
    ) -> Result<Health, String> {
        const NEAREST: usize = 5;
        self.refresh(conn, model)?;
        let waiting = conn
            .query_row(
                &format!("SELECT COUNT(*) {WAITING}"),
                [MEANING_VERSION],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| e.to_string())?;
        let mut health = Health {
            texts: self.graphs.values().map(|g| g.current.len()).sum(),
            waiting: usize::try_from(waiting).unwrap_or_default(),
            tried: 0,
            nearest: 0,
            found: 0,
        };
        let apart = (health.texts / tries.max(1)).max(1);
        for graph in self.graphs.values_mut() {
            let mut ids: Vec<String> = graph.current.keys().cloned().collect();
            ids.sort();
            let all: Vec<(String, Vec<f32>)> = ids
                .into_iter()
                .filter_map(|id| Some((id.clone(), vector_of(conn, &id)?)))
                .collect();
            for (_, question) in all.iter().step_by(apart) {
                let mut exact: Vec<f32> = all.iter().map(|(_, v)| dot(question, v)).collect();
                exact.sort_by(|a, b| b.total_cmp(a));
                exact.truncate(NEAREST);
                let quick = graph.nearest(question, NEAREST);
                health.tried += 1;
                health.nearest += exact.len();
                // By nearness, because the same text can be there twice.
                let last = exact.last().map_or(0.0, |near| near - 0.001);
                health.found += quick.iter().filter(|(_, near)| *near >= last).count();
            }
        }
        Ok(health)
    }

    /// Returns how many saved vectors are not in memory yet. With another `model`
    /// that is all of them.
    pub fn is_behind(&self, conn: &Connection, model: &str) -> usize {
        let since = if self.model == model {
            self.seen_until
        } else {
            -1
        };
        let count = "SELECT COUNT(*) FROM vectors WHERE version = ?1 AND updated_at > ?2";
        let new = conn.query_row(count, params![MEANING_VERSION, since], |r| {
            r.get::<_, i64>(0)
        });
        new.map_or(0, |new| usize::try_from(new).unwrap_or_default())
    }

    /// Reads the vectors that were saved since the last time, and drops those
    /// of deleted chunks. If `model` is another one than before, it starts from
    /// nothing.
    pub fn refresh(&mut self, conn: &Connection, model: &str) -> Result<(), String> {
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
                "SELECT v.chunk_id, v.vector, v.updated_at, c.source FROM vectors v
                 JOIN chunks c ON c.id = v.chunk_id
                 WHERE v.version = ?1 AND v.updated_at >= ?2
                 ORDER BY v.updated_at, v.chunk_id",
            )
            .map_err(text)?;
        let mut rows = statement
            .query(params![MEANING_VERSION, self.seen_until])
            .map_err(text)?;
        while let Some(row) = rows.next().map_err(text)? {
            let chunk: String = row.get(0).map_err(text)?;
            let bytes: Vec<u8> = row.get(1).map_err(text)?;
            let updated: i64 = row.get(2).map_err(text)?;
            let source: String = row.get(3).map_err(text)?;
            let vector = floats(&bytes);
            let graph = self.graphs.entry(source).or_insert_with(|| Graph {
                links: Hnsw::new(vector.len()),
                chunks: Vec::new(),
                current: HashMap::new(),
            });
            if updated == self.seen_until && graph.current.contains_key(&chunk) {
                continue;
            }
            if vector.len() != graph.links.dims() {
                continue;
            }
            let item = graph.links.insert(&vector)?;
            graph.chunks.resize(item as usize + 1, String::new());
            graph.chunks[item as usize] = chunk.clone();
            graph.current.insert(chunk, item);
            self.seen_until = updated;
        }
        self.let_go(conn).map_err(text)
    }

    // ============================================================================
    // Internal Helpers: Reading and Comparing
    // ============================================================================

    /// Forgets the chunks that were deleted.
    ///
    /// Everything new was read just before. So if more is known here than there is
    /// in the database, something was deleted, and only then is the whole list
    /// compared.
    fn let_go(&mut self, conn: &Connection) -> rusqlite::Result<()> {
        const THERE: &str = "from vectors v join chunks c on c.id = v.chunk_id
             where v.version = ?1";
        let known: usize = self.graphs.values().map(|g| g.current.len()).sum();
        let count = format!("SELECT COUNT(*) {THERE}");
        let there: i64 = conn.query_row(&count, [MEANING_VERSION], |r| r.get(0))?;
        if usize::try_from(there).is_ok_and(|there| there < known) {
            let mut all = conn.prepare(&format!("SELECT v.chunk_id {THERE}"))?;
            let ids = all.query_map([MEANING_VERSION], |r| r.get::<_, String>(0))?;
            let ids: HashSet<String> = ids.collect::<rusqlite::Result<_>>()?;
            for graph in self.graphs.values_mut() {
                graph.current.retain(|chunk, _| ids.contains(chunk));
            }
        }
        for graph in self.graphs.values_mut() {
            graph.make_small();
        }
        Ok(())
    }
}

/// Returns the numbers of a vector as it lies in the database, short or in
/// full.
pub(crate) fn floats(bytes: &[u8]) -> Vec<f32> {
    Packed::of(bytes).unpack()
}

/// The vector of one chunk, when it has one.
pub fn vector_of(conn: &Connection, chunk: &str) -> Option<Vec<f32>> {
    conn.prepare_cached("SELECT vector FROM vectors WHERE chunk_id = ?1 AND version = ?2")
        .ok()?
        .query_row(params![chunk, MEANING_VERSION], |r| r.get::<_, Vec<u8>>(0))
        .ok()
        .map(|bytes| floats(&bytes))
}

/// Returns the dot product of two vectors. For vectors of length one that is
/// their cosine similarity.
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Knows a few topics, so "aeroplane" and "flight" land close together.
    #[derive(Default)]
    pub(crate) struct ToyModel {
        pub(crate) texts_seen: AtomicUsize,
    }

    impl Embedder for ToyModel {
        /// Always the same name, so nothing is ever made anew.
        fn model(&self) -> &str {
            "toy"
        }

        /// Counts the words of each topic in a text. The small number at the
        /// end keeps a text without any of them from being all zeros.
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

    /// Saves a chat chunk with this id and text.
    pub(crate) fn add(conn: &Connection, id: &str, text: &str) {
        add_to(conn, SearchSource::Chat, id, text);
    }

    /// Saves a chunk of the given kind with this id and text.
    pub(crate) fn add_to(conn: &Connection, source: SearchSource, id: &str, text: &str) {
        database::insert_chunk(
            conn, id, &source, "global", "chat/1", 1, 1, text, None, None, None, None, None, None,
            None, None,
        )
        .unwrap();
    }

    /// A question finds the text about the same topic, and text that was added
    /// later.
    #[test]
    fn finds_the_same_idea_in_other_words() {
        let dir = tempfile::tempdir().unwrap();
        let conn = database::open_database_at(&dir.path().join("i.sqlite")).unwrap();
        let model = ToyModel::default();
        add(&conn, "trip", "The flight to Lisbon leaves at nine");
        add(&conn, "food", "Bake the loaf for an hour");
        assert_eq!(catch_up(&conn, &model, 100).unwrap(), 2);

        let mut index = MeaningIndex::default();
        let mut ask = |question: &str| {
            let question = index.read(&conn, &model, question).unwrap();
            index.nearest(&question, &[SearchSource::Chat], 1)[0]
                .0
                .clone()
        };
        assert_eq!(ask("when is my aeroplane"), "trip");

        // Text added later is found without starting over.
        std::thread::sleep(std::time::Duration::from_millis(5));
        add(&conn, "noise", "It is too loud, lower the volume");
        catch_up(&conn, &model, 100).unwrap();
        assert_eq!(ask("sound"), "noise");
    }

    /// Text that was read already is not sent to the model again.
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

    /// 100 pieces of code that fit better do not keep a chat from being found,
    /// and the check of the index finds nothing missing.
    #[test]
    fn nothing_else_takes_the_places_of_a_chat() {
        let dir = tempfile::tempdir().unwrap();
        let conn = database::open_database_at(&dir.path().join("i.sqlite")).unwrap();
        let model = ToyModel::default();
        for i in 0..100 {
            let id = format!("code {i:03}");
            add_to(&conn, SearchSource::Code, &id, "flight aeroplane airport");
        }
        add(
            &conn,
            "trip",
            "The flight to Lisbon, and bread for on the way",
        );
        while catch_up(&conn, &model, 50).unwrap() > 0 {}

        let mut index = MeaningIndex::default();
        let question = index.read(&conn, &model, "aeroplane").unwrap();
        let hits = index.nearest(&question, &[SearchSource::Chat], 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "trip");

        add(&conn, "later", "bake a loaf");
        let health = index.health(&conn, "toy", 20).unwrap();
        assert_eq!((health.texts, health.waiting), (101, 1));
        assert!(health.tried >= 20, "{health:?}");
        assert_eq!(health.found, health.nearest);
    }

    /// Chats are rewritten and deleted all the time. Neither what is gone nor
    /// what was replaced takes the place of anything, or piles up.
    #[test]
    fn what_is_gone_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let conn = database::open_database_at(&dir.path().join("i.sqlite")).unwrap();
        let model = ToyModel::default();
        let mut index = MeaningIndex::default();
        for round in 0..100 {
            add(&conn, "changes", &format!("bread, for the time {round}"));
            add(&conn, &format!("goes {round}"), "the flight to Lisbon");
            catch_up(&conn, &model, 100).unwrap();
            index.read(&conn, &model, "bread").unwrap();
            let gone = format!("goes {round}");
            conn.execute("DELETE FROM chunks WHERE id = ?1", [&gone])
                .unwrap();
            // Something new comes at the same time, so the number is the same.
            add(&conn, &format!("stays {}", round % 5), "a loud sound");
            catch_up(&conn, &model, 100).unwrap();
            let question = index.read(&conn, &model, "aeroplane").unwrap();
            let found = index.nearest(&question, &[], 10);
            assert!(found.iter().all(|(id, _)| *id != gone), "{found:?}");
        }
        let graph = index.graphs.values().next().unwrap();
        assert_eq!(graph.current.len(), 6);
        assert!(graph.chunks.len() < 100, "{}", graph.chunks.len());
    }
}

// END OF FILE
