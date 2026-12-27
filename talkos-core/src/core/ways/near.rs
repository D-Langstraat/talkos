//! What is said nearly like it: an HNSW graph that lies in the database.
//!
//! The graph for the search in files is held in memory and linked anew at every
//! start. What one person says over the years should cost neither: a row here
//! has the vector of one phrase and whom it is linked to, and a search reads
//! the few hundred rows that it walks past. A new phrase reads as many and
//! writes a few dozen. When a phrase is forgotten its row is gone, and with it
//! everything that the graph knew of it.
//!
//! A vector is cut to its first 256 numbers, each in one byte. The embedding
//! model is made for being cut, and here it only has to say what lies near.

use rusqlite::{params, Connection, OptionalExtension};
use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap, HashSet};

pub const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS learned_near (
        way INTEGER PRIMARY KEY REFERENCES learned_ways(id) ON DELETE CASCADE,
        level INTEGER NOT NULL,
        vector BLOB NOT NULL,
        links BLOB NOT NULL
    );
    CREATE INDEX IF NOT EXISTS learned_near_top ON learned_near (level) WHERE level > 0;
";

/// As many numbers of a vector are kept.
const WIDTH: usize = 256;
/// Links of one phrase on the upper layers. On the lowest it's twice that.
const LINKS: usize = 16;
/// How many candidates are looked at for a new one, and for a question.
const WHEN_NEW: usize = 80;
const WHEN_ASKED: usize = 64;
const HIGHEST: usize = 8;

type Failed = rusqlite::Error;

/// The numbers in one byte each, and how long that vector is.
#[derive(Debug, Clone)]
struct Small {
    numbers: Vec<i8>,
    length: f32,
}

impl Small {
    fn of(vector: &[f32]) -> Option<Self> {
        let cut = &vector[..vector.len().min(WIDTH)];
        let most = cut.iter().fold(0.0f32, |most, x| most.max(x.abs()));
        if !most.is_finite() || most == 0.0 {
            return None;
        }
        let numbers = cut.iter().map(|x| (x / most * 127.0).round() as i8);
        Some(Self::from_numbers(numbers.collect()))
    }

    fn from_numbers(numbers: Vec<i8>) -> Self {
        let length = (dot(&numbers, &numbers) as f32).sqrt().max(1.0);
        Self { numbers, length }
    }

    fn near(&self, other: &Self) -> f32 {
        dot(&self.numbers, &other.numbers) as f32 / (self.length * other.length)
    }

    fn bytes(&self) -> Vec<u8> {
        self.numbers.iter().map(|n| n.to_le_bytes()[0]).collect()
    }
}

fn dot(a: &[i8], b: &[i8]) -> i32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| i32::from(*x) * i32::from(*y))
        .sum()
}

#[derive(Debug, Clone)]
struct Node {
    vector: Small,
    /// Neighbors on each layer that it is on.
    links: Vec<Vec<u32>>,
}

impl Node {
    fn links_as_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for layer in &self.links {
            bytes.extend((layer.len() as u16).to_le_bytes());
            bytes.extend(layer.iter().flat_map(|way| way.to_le_bytes()));
        }
        bytes
    }

    fn links_from_bytes(mut bytes: &[u8]) -> Vec<Vec<u32>> {
        let mut layers = Vec::new();
        while let Some((count, rest)) = bytes.split_first_chunk::<2>() {
            let count = usize::from(u16::from_le_bytes(*count)) * 4;
            let (layer, rest) = rest.split_at(count.min(rest.len()));
            let ways = layer.as_chunks::<4>().0.iter();
            layers.push(ways.map(|way| u32::from_le_bytes(*way)).collect());
            bytes = rest;
        }
        layers
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Scored {
    near: f32,
    way: u32,
}

impl Eq for Scored {}
impl Ord for Scored {
    fn cmp(&self, other: &Self) -> Ordering {
        let near = self.near.total_cmp(&other.near);
        near.then_with(|| other.way.cmp(&self.way))
    }
}
impl PartialOrd for Scored {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// How high a phrase reaches. It goes by its number, so that the same phrases
/// always make the same graph.
fn level_of(way: u32) -> usize {
    // One in sixteen goes one up.
    let mixed = u64::from(way)
        .wrapping_add(1)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mixed = (mixed ^ (mixed >> 32)).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    let mixed = mixed ^ (mixed >> 32);
    ((mixed.trailing_zeros() / 4) as usize).min(HIGHEST)
}

/// The graph for as long as one thing is done with it. What was read once
/// isn't read again.
pub struct Near<'a> {
    db: &'a Connection,
    seen: HashMap<u32, Option<Node>>,
    changed: HashSet<u32>,
}

impl<'a> Near<'a> {
    pub fn new(db: &'a Connection) -> Self {
        Self {
            db,
            seen: HashMap::new(),
            changed: HashSet::new(),
        }
    }

    /// `None` for a phrase that was forgotten: others may still point there.
    fn node(&mut self, way: u32) -> Result<Option<&Node>, Failed> {
        if !self.seen.contains_key(&way) {
            let mut ask = self
                .db
                .prepare_cached("SELECT vector, links FROM learned_near WHERE way = ?1")?;
            let node = ask
                .query_row([way], |row| {
                    let numbers = row.get_ref(0)?.as_blob()?;
                    let numbers = numbers.iter().map(|b| i8::from_le_bytes([*b]));
                    Ok(Node {
                        vector: Small::from_numbers(numbers.collect()),
                        links: Node::links_from_bytes(row.get_ref(1)?.as_blob()?),
                    })
                })
                .optional()?;
            self.seen.insert(way, node);
        }
        Ok(self.seen.get(&way).and_then(Option::as_ref))
    }

    fn near(&mut self, way: u32, to: &Small) -> Result<Option<Scored>, Failed> {
        let node = self.node(way)?;
        Ok(node.map(|node| Scored {
            near: node.vector.near(to),
            way,
        }))
    }

    /// Where every walk begins: one of those that reach highest.
    fn top(&self) -> Result<Option<(u32, usize)>, Failed> {
        let row = |row: &rusqlite::Row| Ok((row.get(0)?, row.get::<_, i64>(1)? as usize));
        let highest = "SELECT way, level FROM learned_near WHERE level > 0
                       ORDER BY level DESC, way LIMIT 1";
        let first = "SELECT way, level FROM learned_near ORDER BY way LIMIT 1";
        let highest = self.db.prepare_cached(highest)?.query_row([], row);
        match highest.optional()? {
            Some(top) => Ok(Some(top)),
            None => self.db.prepare_cached(first)?.query_row([], row).optional(),
        }
    }

    fn links(&mut self, way: u32, layer: usize) -> Result<Vec<u32>, Failed> {
        let node = self.node(way)?;
        let links = node.and_then(|node| node.links.get(layer));
        Ok(links.cloned().unwrap_or_default())
    }

    /// The best that can be found on one layer, the nearest first.
    fn on_layer(
        &mut self,
        to: &Small,
        from: &[u32],
        most: usize,
        layer: usize,
    ) -> Result<Vec<Scored>, Failed> {
        let mut been: HashSet<u32> = HashSet::new();
        let mut next: BinaryHeap<Scored> = BinaryHeap::new();
        let mut best: BinaryHeap<Reverse<Scored>> = BinaryHeap::new();
        for way in from {
            if been.insert(*way) {
                if let Some(scored) = self.near(*way, to)? {
                    next.push(scored);
                    best.push(Reverse(scored));
                }
            }
        }
        while let Some(current) = next.pop() {
            let worst = best.peek().map(|r| r.0);
            if best.len() >= most && worst.is_some_and(|worst| current < worst) {
                break;
            }
            for way in self.links(current.way, layer)? {
                if !been.insert(way) {
                    continue;
                }
                let Some(scored) = self.near(way, to)? else {
                    continue;
                };
                if best.len() < most || best.peek().is_some_and(|worst| scored > worst.0) {
                    next.push(scored);
                    best.push(Reverse(scored));
                    if best.len() > most {
                        best.pop();
                    }
                }
            }
        }
        let mut found: Vec<Scored> = best.into_iter().map(|r| r.0).collect();
        found.sort_by(|a, b| b.cmp(a));
        Ok(found)
    }

    /// Near ones that aren't all in the same corner, so that no group of
    /// phrases becomes an island.
    fn spread(&mut self, sorted: &[Scored], most: usize) -> Result<Vec<u32>, Failed> {
        let mut chosen: Vec<(u32, Small)> = Vec::with_capacity(most);
        let mut left = Vec::new();
        for one in sorted {
            if chosen.len() == most {
                break;
            }
            let Some(node) = self.node(one.way)? else {
                continue;
            };
            let vector = node.vector.clone();
            let crowded = chosen.iter().any(|(_, c)| c.near(&vector) > one.near);
            match crowded {
                true => left.push(one.way),
                false => chosen.push((one.way, vector)),
            }
        }
        let mut ways: Vec<u32> = chosen.into_iter().map(|(way, _)| way).collect();
        let room = most - ways.len();
        ways.extend(left.into_iter().take(room));
        Ok(ways)
    }

    fn room_on(layer: usize) -> usize {
        match layer {
            0 => 2 * LINKS,
            _ => LINKS,
        }
    }

    /// Link `way` to these, or to the best of them when they are too many.
    fn link(&mut self, way: u32, layer: usize, mut to: Vec<u32>) -> Result<(), Failed> {
        let most = Self::room_on(layer);
        to.retain(|other| *other != way);
        if to.len() > most {
            let Some(vector) = self.node(way)?.map(|node| node.vector.clone()) else {
                return Ok(());
            };
            let mut scored = Vec::with_capacity(to.len());
            for other in to {
                scored.extend(self.near(other, &vector)?);
            }
            scored.sort_by(|a, b| b.cmp(a));
            to = self.spread(&scored, most)?;
        }
        if let Some(Some(node)) = self.seen.get_mut(&way) {
            if let Some(links) = node.links.get_mut(layer) {
                *links = to;
                self.changed.insert(way);
            }
        }
        Ok(())
    }

    fn write(&mut self) -> Result<(), Failed> {
        let mut write = self
            .db
            .prepare_cached("UPDATE learned_near SET links = ?2 WHERE way = ?1")?;
        for way in self.changed.drain() {
            if let Some(Some(node)) = self.seen.get(&way) {
                write.execute(params![way, node.links_as_bytes()])?;
            }
        }
        Ok(())
    }

    /// Put a phrase in its place. Again, when it has one already.
    pub fn add(&mut self, way: u32, vector: &[f32]) -> Result<(), Failed> {
        let Some(vector) = Small::of(vector) else {
            return Ok(());
        };
        self.take_out(way)?;
        let level = level_of(way);
        let top = self.top()?;
        self.db
            .prepare_cached(
                "INSERT INTO learned_near (way, level, vector, links) VALUES (?1, ?2, ?3, ?4)",
            )?
            .execute(params![way, level as i64, vector.bytes(), Vec::<u8>::new()])?;
        self.seen.insert(
            way,
            Some(Node {
                vector: vector.clone(),
                links: vec![Vec::new(); level + 1],
            }),
        );
        self.changed.insert(way);
        let Some((start, highest)) = top else {
            return self.write();
        };
        let mut from = vec![start];
        for layer in (level + 1..=highest).rev() {
            let best = self.on_layer(&vector, &from, 1, layer)?;
            from = best.iter().map(|s| s.way).collect();
        }
        for layer in (0..=level.min(highest)).rev() {
            let found = self.on_layer(&vector, &from, WHEN_NEW, layer)?;
            let to = self.spread(&found, LINKS)?;
            for other in &to {
                let mut links = self.links(*other, layer)?;
                links.push(way);
                self.link(*other, layer, links)?;
            }
            self.link(way, layer, to)?;
            from = found.iter().map(|s| s.way).collect();
        }
        self.write()
    }

    /// Take a phrase out, and link those around it to each other.
    pub fn take_out(&mut self, way: u32) -> Result<(), Failed> {
        let Some(node) = self.node(way)?.cloned() else {
            return Ok(());
        };
        for (layer, around) in node.links.iter().enumerate() {
            for other in around {
                let mut links = self.links(*other, layer)?;
                if !links.contains(&way) {
                    continue;
                }
                links.retain(|to| *to != way);
                let new = around
                    .iter()
                    .filter(|to| *to != other && !links.contains(to));
                let new: Vec<u32> = new.copied().collect();
                links.extend(new);
                self.link(*other, layer, links)?;
            }
        }
        self.seen.insert(way, None);
        self.changed.remove(&way);
        self.db
            .prepare_cached("DELETE FROM learned_near WHERE way = ?1")?
            .execute([way])?;
        self.write()
    }

    /// The phrases that lie nearest, and how near.
    pub fn nearest(&mut self, to: &[f32], most: usize) -> Result<Vec<(u32, f32)>, Failed> {
        let (Some(to), Some((start, highest))) = (Small::of(to), self.top()?) else {
            return Ok(Vec::new());
        };
        let mut from = vec![start];
        for layer in (1..=highest).rev() {
            let best = self.on_layer(&to, &from, 1, layer)?;
            from = best.iter().map(|s| s.way).collect();
        }
        let found = self.on_layer(&to, &from, WHEN_ASKED.max(most), 0)?;
        let found = found.into_iter().take(most);
        Ok(found.map(|s| (s.way, s.near)).collect())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Numbers that look like chance and are the same every time.
    fn made_up(seed: u64, width: usize) -> Vec<f32> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / (1u64 << 24) as f32 - 0.5
        };
        (0..width).map(|_| next()).collect()
    }

    /// Phrases come in groups that mean about the same.
    pub fn phrase(way: u64) -> Vec<f32> {
        let (group, own) = (made_up(way % 97 + 1, 768), made_up(way + 1000, 768));
        group.iter().zip(own).map(|(g, o)| g + 0.7 * o).collect()
    }

    fn filled(count: u32) -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE learned_ways (id INTEGER PRIMARY KEY AUTOINCREMENT);")
            .unwrap();
        db.execute_batch(TABLE).unwrap();
        for way in 1..=count {
            db.execute("INSERT INTO learned_ways (id) VALUES (?1)", [way])
                .unwrap();
            Near::new(&db).add(way, &phrase(way.into())).unwrap();
        }
        db
    }

    fn by_looking_at_all(to: u64, count: u32, without: &[u32]) -> Vec<u32> {
        let to = Small::of(&phrase(to)).unwrap();
        let mut all: Vec<Scored> = (1..=count)
            .filter(|way| !without.contains(way))
            .map(|way| Scored {
                near: Small::of(&phrase(way.into())).unwrap().near(&to),
                way,
            })
            .collect();
        all.sort_by(|a, b| b.cmp(a));
        all.iter().take(5).map(|s| s.way).collect()
    }

    fn hits(db: &Connection, count: u32, without: &[u32]) -> usize {
        let mut hits = 0;
        for to in 5000..5040 {
            let found = Near::new(db).nearest(&phrase(to), 5).unwrap();
            let real = by_looking_at_all(to, count, without);
            hits += found.iter().filter(|(way, _)| real.contains(way)).count();
        }
        hits
    }

    #[test]
    fn finds_what_looking_at_all_of_them_finds() {
        let db = filled(800);
        let hits = hits(&db, 800, &[]);
        assert!(hits >= 190, "{hits} of 200");
    }

    #[test]
    fn what_is_taken_out_is_gone_and_the_rest_is_still_found() {
        let db = filled(600);
        let gone: Vec<u32> = (1..=600).filter(|way| way % 3 == 0).collect();
        for way in &gone {
            Near::new(&db).take_out(*way).unwrap();
        }
        let rows: i64 = db
            .query_row("SELECT count(*) FROM learned_near", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 400);
        let hits = hits(&db, 600, &gone);
        assert!(hits >= 190, "{hits} of 200");
        for to in 5000..5040 {
            let found = Near::new(&db).nearest(&phrase(to), 5).unwrap();
            assert!(found.iter().all(|(way, _)| !gone.contains(way)));
        }
    }

    #[test]
    fn one_in_sixteen_reaches_the_next_layer() {
        let up = (0..16_000).filter(|way| level_of(*way) > 0).count();
        assert!((800..1200).contains(&up), "{up}");
    }
}
