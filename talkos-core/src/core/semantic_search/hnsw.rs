// ============================================================================
// File: talkos-core/src/core/semantic_search/hnsw.rs
// Module: HNSW Graph (Hierarchical Navigable Small World)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds the stored vectors nearest to a question without comparing it with
// every one of them (ST-0902). meaning.rs uses it for search by meaning.
//
// How it works: every vector is a node with links to some near ones. A few
// nodes also live on higher layers, where the links reach further. A search
// starts at the top, walks from node to node towards the question, and goes
// down a layer when nothing nearer is linked.
//
// Why this is written here instead of pulled in as a crate:
//   - TalkOS vectors come in two shapes: feature-hashed text vectors, which are
//     4096 wide but almost entirely zero, and dense model embeddings. Keeping
//     the hashed ones sparse makes 100k chunks fit in tens of MB instead of
//     1.6 GB. General-purpose crates assume dense input.
//   - The graph must be reproducible: same vectors in the same order produce
//     the same graph and the same results. Node levels therefore come from a
//     fixed hash of the node number, never from a random number generator.
//
// The graph only chooses which vectors are compared. Every similarity that it
// returns is computed exactly, so a near vector can be missed now and then, but
// a score is never wrong.
// ============================================================================

use std::cmp::{Ordering, Reverse};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BinaryHeap, HashMap};
use std::hash::{Hash, Hasher};

/// Links kept per node on the upper layers.
pub const DEFAULT_M: usize = 16;
/// Candidate list size while building. Higher is slower to build, better recall.
pub const DEFAULT_EF_CONSTRUCTION: usize = 100;
/// Hard ceiling on graph height. 16^8 is far beyond any on-device corpus.
const MAX_LEVEL: usize = 8;

// ============================================================================
// Vectors
// ============================================================================

/// A stored vector, in whichever of the two forms is smaller. Assumed to be
/// L2-normalized (of length one) by the caller: then the dot product of two
/// vectors is their cosine similarity.
#[derive(Debug, Clone, PartialEq)]
pub enum StoredVector {
    Dense(Box<[f32]>),
    /// Parallel arrays, indices strictly ascending.
    Sparse {
        indices: Box<[u16]>,
        values: Box<[f32]>,
    },
}

impl StoredVector {
    /// Store `v` in whichever form is smaller.
    pub fn from_dense(v: &[f32]) -> Self {
        let non_zero = v.iter().filter(|x| **x != 0.0).count();
        // A sparse entry costs 6 bytes against 4 for a dense one.
        if v.len() <= usize::from(u16::MAX) && non_zero * 6 < v.len() * 4 {
            let mut indices = Vec::with_capacity(non_zero);
            let mut values = Vec::with_capacity(non_zero);
            for (i, x) in v.iter().enumerate() {
                if *x != 0.0 {
                    indices.push(i as u16);
                    values.push(*x);
                }
            }
            StoredVector::Sparse {
                indices: indices.into_boxed_slice(),
                values: values.into_boxed_slice(),
            }
        } else {
            StoredVector::Dense(v.into())
        }
    }

    /// Returns the vector written out in full, `dims` numbers long.
    fn to_dense(&self, dims: usize) -> Vec<f32> {
        match self {
            StoredVector::Dense(v) => v.to_vec(),
            StoredVector::Sparse { indices, values } => {
                let mut all = vec![0.0; dims];
                for (at, value) in indices.iter().zip(values.iter()) {
                    all[usize::from(*at)] = *value;
                }
                all
            }
        }
    }

    /// Fingerprint used to spot exact repeats.
    fn fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        match self {
            StoredVector::Dense(v) => v.iter().for_each(|x| x.to_bits().hash(&mut h)),
            StoredVector::Sparse { indices, values } => {
                indices.hash(&mut h);
                values.iter().for_each(|x| x.to_bits().hash(&mut h));
            }
        }
        h.finish()
    }

    /// Dot product against a full-width vector.
    fn dot_dense(&self, other: &[f32]) -> f32 {
        match self {
            StoredVector::Dense(a) => dot(a, other),
            StoredVector::Sparse { indices, values } => indices
                .iter()
                .zip(values.iter())
                .map(|(i, v)| v * other.get(usize::from(*i)).copied().unwrap_or(0.0))
                .sum(),
        }
    }

    /// Dot product between two stored vectors.
    fn dot_stored(&self, other: &StoredVector) -> f32 {
        match (self, other) {
            (StoredVector::Dense(a), b) => b.dot_dense(a),
            (a, StoredVector::Dense(b)) => a.dot_dense(b),
            (
                StoredVector::Sparse {
                    indices: ai,
                    values: av,
                },
                StoredVector::Sparse {
                    indices: bi,
                    values: bv,
                },
            ) => {
                // Both lists of places are in ascending order, so one walk
                // through both finds the places they share. Everywhere else one
                // side is zero and adds nothing.
                let (mut i, mut j, mut sum) = (0, 0, 0.0);
                while i < ai.len() && j < bi.len() {
                    match ai[i].cmp(&bi[j]) {
                        Ordering::Less => i += 1,
                        Ordering::Greater => j += 1,
                        Ordering::Equal => {
                            sum += av[i] * bv[j];
                            i += 1;
                            j += 1;
                        }
                    }
                }
                sum
            }
        }
    }
}

/// Returns the dot product of two full vectors of the same length: the sum of
/// the products, place by place.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    // Fixed-width lanes let the compiler vectorize this without unsafe code.
    let mut lanes = [0.0f32; 8];
    let ((a_chunks, a_rest), (b_chunks, b_rest)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    let tail: f32 = a_rest.iter().zip(b_rest).map(|(x, y)| x * y).sum();
    for (x, y) in a_chunks.iter().zip(b_chunks) {
        for l in 0..8 {
            lanes[l] += x[l] * y[l];
        }
    }
    lanes.iter().sum::<f32>() + tail
}

// ============================================================================
// Graph
// ============================================================================

/// (similarity, node). Ordered by similarity, then by lower node number, so
/// equal scores never depend on traversal order.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scored {
    sim: f32,
    node: u32,
}

impl Eq for Scored {}
impl Ord for Scored {
    /// Compares by similarity first. The two node numbers are swapped, so that
    /// the lower one counts as the greater. `total_cmp` puts every float in a
    /// fixed order, even NaN.
    fn cmp(&self, other: &Self) -> Ordering {
        self.sim
            .total_cmp(&other.sim)
            .then_with(|| other.node.cmp(&self.node))
    }
}
impl PartialOrd for Scored {
    /// Same order as `cmp`; there is always one.
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// One vector in the graph, with the items that have it and its links.
#[derive(Debug)]
struct Node {
    vector: StoredVector,
    /// Every item that has exactly this vector. Logs and history repeat the
    /// same line constantly, and hundreds of copies would otherwise link only
    /// to each other and cut the graph into islands.
    items: Vec<u32>,
    /// `links[layer]` holds the neighbors of this node on that layer.
    links: Vec<Vec<u32>>,
}

/// Reusable "have I been here" marks, so a query does not allocate a set.
///
/// A node was seen if its mark equals the number of this round. The next round
/// only counts up, and the old marks need no clearing.
#[derive(Debug, Default)]
struct Visited {
    marks: Vec<u32>,
    round: u32,
}

impl Visited {
    /// Begins a new round for a graph of `len` nodes.
    fn start(&mut self, len: usize) {
        if self.marks.len() < len {
            self.marks.resize(len, 0);
        }
        self.round = self.round.wrapping_add(1);
        // After four billion rounds the number starts again at zero, and an old
        // mark could look like a new one. That is the only time all are
        // cleared.
        if self.round == 0 {
            self.marks.fill(0);
            self.round = 1;
        }
    }

    /// Returns true the first time a node is seen in this round.
    fn insert(&mut self, node: u32) -> bool {
        let mark = &mut self.marks[node as usize];
        let fresh = *mark != self.round;
        *mark = self.round;
        fresh
    }
}

/// An HNSW graph. Items are numbered in insertion order from zero. Items with
/// identical vectors share one graph node.
#[derive(Debug)]
pub struct Hnsw {
    dims: usize,
    m: usize,
    ef_construction: usize,
    items: u32,
    nodes: Vec<Node>,
    by_fingerprint: HashMap<u64, Vec<u32>>,
    entry: Option<u32>,
    visited: Visited,
}

impl Hnsw {
    /// Makes an empty index for vectors that are `dims` wide, with the usual
    /// settings.
    pub fn new(dims: usize) -> Self {
        Self::with_params(dims, DEFAULT_M, DEFAULT_EF_CONSTRUCTION)
    }

    /// Makes an empty index. `m` is the number of links per node,
    /// `ef_construction` the number of candidates looked at for each new one.
    /// More of either finds more and takes longer.
    pub fn with_params(dims: usize, m: usize, ef_construction: usize) -> Self {
        Self {
            dims,
            m: m.max(2),
            ef_construction: ef_construction.max(m),
            items: 0,
            nodes: Vec::new(),
            by_fingerprint: HashMap::new(),
            entry: None,
            visited: Visited::default(),
        }
    }

    /// Number of items, repeats included.
    pub fn len(&self) -> usize {
        self.items as usize
    }

    /// Returns true if nothing was inserted yet.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Returns how wide the vectors have to be.
    pub fn dims(&self) -> usize {
        self.dims
    }

    /// Every vector, with the items that have it.
    pub fn vectors(&self) -> impl Iterator<Item = (&[u32], Vec<f32>)> {
        self.nodes
            .iter()
            .map(|node| (node.items.as_slice(), node.vector.to_dense(self.dims)))
    }

    /// Exact similarity between a query and one stored node.
    fn similarity(&self, node: u32, query: &[f32]) -> f32 {
        self.nodes[node as usize].vector.dot_dense(query)
    }

    /// Add a vector and return its item number.
    ///
    /// Fails when the width is wrong, so one bad row cannot corrupt the graph.
    pub fn insert(&mut self, vector: &[f32]) -> Result<u32, String> {
        if vector.len() != self.dims {
            return Err(format!(
                "vector has {} dimensions, index expects {}",
                vector.len(),
                self.dims
            ));
        }
        if vector.iter().any(|x| !x.is_finite()) {
            return Err("vector contains a non-finite value".to_string());
        }

        let item = self.items;
        self.items = item.checked_add(1).ok_or("index is full")?;

        let stored = StoredVector::from_dense(vector);
        // The fingerprint only narrows it down: two different vectors can have
        // the same one, so they are compared in full.
        let same = self.by_fingerprint.entry(stored.fingerprint()).or_default();
        if let Some(&node) = same
            .iter()
            .find(|&&n| self.nodes[n as usize].vector == stored)
        {
            self.nodes[node as usize].items.push(item);
            return Ok(item);
        }

        let id = self.nodes.len() as u32;
        same.push(id);
        let level = level_for(id, self.m);
        self.nodes.push(Node {
            vector: stored,
            items: vec![item],
            links: vec![Vec::new(); level + 1],
        });

        let Some(mut entry) = self.entry else {
            self.entry = Some(id);
            return Ok(item);
        };
        // A node has one list of links for each layer it lives on, so the
        // length says how high it reaches.
        let top = self.nodes[entry as usize].links.len() - 1;

        // Walk down from the top to the first layer this node lives on.
        for layer in (level + 1..=top).rev() {
            entry = self.greedy(vector, entry, layer);
        }

        let mut entries = vec![entry];
        for layer in (0..=level.min(top)).rev() {
            let found = self.search_layer(vector, &entries, self.ef_construction, layer);
            let neighbors = self.select_diverse(&found, self.m);
            for &n in &neighbors {
                self.connect(n, id, layer);
            }
            self.nodes[id as usize].links[layer] = neighbors;
            entries = found.iter().map(|s| s.node).collect();
        }

        // Searches start at the highest node, so a node that reaches higher
        // than all others takes that place.
        if level > top {
            self.entry = Some(id);
        }
        Ok(item)
    }

    /// The `k` most similar items, best first. `ef` trades speed for recall.
    ///
    /// Returns pairs of item number and similarity. The list is empty when the
    /// index is empty or the question is not as wide as the vectors. A greater
    /// `ef` looks at more nodes.
    pub fn search(&mut self, query: &[f32], k: usize, ef: usize) -> Vec<(u32, f32)> {
        let Some(mut entry) = self.entry else {
            return Vec::new();
        };
        if k == 0 || query.len() != self.dims {
            return Vec::new();
        }
        let top = self.nodes[entry as usize].links.len() - 1;
        for layer in (1..=top).rev() {
            entry = self.greedy(query, entry, layer);
        }
        let found = self.search_layer(query, &[entry], ef.max(k), 0);
        found
            .iter()
            .flat_map(|s| {
                let items = &self.nodes[s.node as usize].items;
                items.iter().map(|&item| (item, s.sim))
            })
            .take(k)
            .collect()
    }

    /// Follow the single best link until nothing nearby is closer.
    ///
    /// Returns the node where it stops. It begins at `start` and uses only the
    /// links on `layer`.
    fn greedy(&self, query: &[f32], start: u32, layer: usize) -> u32 {
        let mut best = Scored {
            sim: self.similarity(start, query),
            node: start,
        };
        loop {
            let next = self.nodes[best.node as usize].links[layer]
                .iter()
                .map(|&node| Scored {
                    sim: self.similarity(node, query),
                    node,
                })
                .max();
            match next {
                Some(n) if n > best => best = n,
                _ => return best.node,
            }
        }
    }

    /// Best-first search of one layer. Returns up to `ef` nodes, best first.
    ///
    /// It begins at all of `entries`. `frontier` holds the nodes whose links
    /// are still to be followed, the best on top. `best` holds the results so
    /// far, and `Reverse` puts the worst of them on top, where it is quick to
    /// look at and to drop.
    fn search_layer(
        &mut self,
        query: &[f32],
        entries: &[u32],
        ef: usize,
        layer: usize,
    ) -> Vec<Scored> {
        // The marks are taken out of `self` while they are used, because the
        // borrow checker does not allow changing them and reading the nodes at
        // once. They are put back at the end.
        let mut visited = std::mem::take(&mut self.visited);
        visited.start(self.nodes.len());

        let mut frontier: BinaryHeap<Scored> = BinaryHeap::new();
        let mut best: BinaryHeap<Reverse<Scored>> = BinaryHeap::new();
        for &node in entries {
            if visited.insert(node) {
                let s = Scored {
                    sim: self.similarity(node, query),
                    node,
                };
                frontier.push(s);
                best.push(Reverse(s));
            }
        }
        while best.len() > ef {
            best.pop();
        }

        while let Some(current) = frontier.pop() {
            let worst = best.peek().map(|r| r.0);
            // The best node left is worse than the worst result, so nothing
            // that it links to is likely to help.
            if best.len() >= ef && worst.is_some_and(|w| current < w) {
                break;
            }
            for &node in &self.nodes[current.node as usize].links[layer] {
                if !visited.insert(node) {
                    continue;
                }
                let s = Scored {
                    sim: self.similarity(node, query),
                    node,
                };
                if best.len() < ef || best.peek().is_some_and(|w| s > w.0) {
                    frontier.push(s);
                    best.push(Reverse(s));
                    if best.len() > ef {
                        best.pop();
                    }
                }
            }
        }

        self.visited = visited;
        let mut out: Vec<Scored> = best.into_iter().map(|r| r.0).collect();
        out.sort_by(|a, b| b.cmp(a));
        out
    }

    /// Pick up to `max` neighbors that are close to the new node but not
    /// redundant with each other. Without this, tight clusters (many near
    /// identical log lines, say) become islands the search cannot leave.
    ///
    /// `sorted` must have the best first. A candidate is redundant when it is
    /// closer to one that was already chosen than to the new node. If there is
    /// still room at the end, the best of the redundant ones fill it.
    fn select_diverse(&self, sorted: &[Scored], max: usize) -> Vec<u32> {
        let mut chosen: Vec<Scored> = Vec::with_capacity(max);
        let mut skipped: Vec<u32> = Vec::new();
        for &candidate in sorted {
            if chosen.len() == max {
                break;
            }
            let vector = &self.nodes[candidate.node as usize].vector;
            let redundant = chosen
                .iter()
                .any(|c| self.nodes[c.node as usize].vector.dot_stored(vector) > candidate.sim);
            if redundant {
                skipped.push(candidate.node);
            } else {
                chosen.push(candidate);
            }
        }
        let mut out: Vec<u32> = chosen.into_iter().map(|s| s.node).collect();
        for node in skipped {
            if out.len() == max {
                break;
            }
            out.push(node);
        }
        out
    }

    /// Link `from` to `to`, trimming `from` back to its limit when it is full.
    fn connect(&mut self, from: u32, to: u32, layer: usize) {
        let limit = if layer == 0 { self.m * 2 } else { self.m };
        let links = &mut self.nodes[from as usize].links[layer];
        links.push(to);
        if links.len() <= limit {
            return;
        }
        let candidates = links.clone();
        let origin = &self.nodes[from as usize].vector;
        let mut scored: Vec<Scored> = candidates
            .into_iter()
            .map(|node| Scored {
                sim: origin.dot_stored(&self.nodes[node as usize].vector),
                node,
            })
            .collect();
        scored.sort_by(|a, b| b.cmp(a));
        let kept = self.select_diverse(&scored, limit);
        self.nodes[from as usize].links[layer] = kept;
    }
}

/// Returns the highest layer for a node.
///
/// Each layer has about 1/m of the nodes of the one below. The choice looks
/// random but comes from a fixed hash of `id`, so it is always the same.
fn level_for(id: u32, m: usize) -> usize {
    // These steps mix the bits of the number (the SplitMix64 method), so that
    // neighboring ids give very different results.
    let mut z = u64::from(id).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    // The upper 53 bits become a number above 0 and up to 1. That is as many
    // bits as an f64 holds exactly, and the +1 keeps ln() away from zero.
    let unit = ((z >> 11) as f64 + 1.0) / (1u64 << 53) as f64;
    ((-unit.ln() / (m as f64).ln()) as usize).min(MAX_LEVEL)
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Small fixed generator so tests never depend on a crate or the clock.
    struct Lcg(u64);
    impl Lcg {
        /// Returns the next pseudo random number.
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }
        /// Returns the next number from 0 up to, but not including, 1.
        fn unit(&mut self) -> f32 {
            (self.next() % 10_000) as f32 / 10_000.0
        }
    }

    /// Returns the vector scaled to a length of one.
    fn normalize(mut v: Vec<f32>) -> Vec<f32> {
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        v.iter_mut().for_each(|x| *x /= n);
        v
    }

    /// Returns a random vector of length one, `dims` wide and full of numbers.
    fn dense(rng: &mut Lcg, dims: usize) -> Vec<f32> {
        normalize((0..dims).map(|_| rng.unit() - 0.5).collect())
    }

    /// Mimics hashed text: 40 words out of a skewed vocabulary, 4096 wide.
    fn sparse(rng: &mut Lcg, topic: u64) -> Vec<f32> {
        let mut v = vec![0.0; 4096];
        for i in 0..40 {
            let word = if i < 15 {
                topic * 97 + rng.next() % 30
            } else {
                rng.next() % 3000
            };
            let slot = (word.wrapping_mul(2_654_435_761) % 4096) as usize;
            v[slot] += if word % 2 == 0 { 1.0 } else { -1.0 };
        }
        v[7] += 0.1;
        normalize(v)
    }

    /// Returns the true `k` nearest to `q`, found by comparing with everything.
    fn brute(data: &[Vec<f32>], q: &[f32], k: usize) -> Vec<u32> {
        let mut s: Vec<Scored> = data
            .iter()
            .enumerate()
            .map(|(i, v)| Scored {
                sim: dot(v, q),
                node: i as u32,
            })
            .collect();
        s.sort_by(|a, b| b.cmp(a));
        s.into_iter().take(k).map(|s| s.node).collect()
    }

    /// Returns the share of the true ten nearest that the graph finds, from 0
    /// to 1, over all queries.
    fn recall(data: &[Vec<f32>], queries: &[Vec<f32>], ef: usize) -> f64 {
        let mut index = Hnsw::new(data[0].len());
        for v in data {
            index.insert(v).unwrap();
        }
        let mut hits = 0;
        for q in queries {
            let want = brute(data, q, 10);
            let got = index.search(q, 10, ef);
            hits += got.iter().filter(|(n, _)| want.contains(n)).count();
        }
        hits as f64 / (queries.len() * 10) as f64
    }

    /// A search in an empty index gives an empty list.
    #[test]
    fn empty_index_returns_nothing() {
        let mut index = Hnsw::new(4);
        assert!(index.search(&[1.0, 0.0, 0.0, 0.0], 5, 10).is_empty());
    }

    /// A vector that is too short or holds NaN is refused and leaves nothing
    /// behind.
    #[test]
    fn rejects_bad_vectors() {
        let mut index = Hnsw::new(4);
        assert!(index.insert(&[1.0, 0.0]).is_err());
        assert!(index.insert(&[f32::NAN, 0.0, 0.0, 0.0]).is_err());
        assert!(index.is_empty());
    }

    /// The dot product is the same in all combinations of the two forms.
    #[test]
    fn sparse_and_dense_dots_agree() {
        let mut rng = Lcg(3);
        let (a, b) = (sparse(&mut rng, 1), sparse(&mut rng, 1));
        let expected = dot(&a, &b);
        let (sa, sb) = (StoredVector::from_dense(&a), StoredVector::from_dense(&b));
        assert!(matches!(sa, StoredVector::Sparse { .. }));
        assert!((sa.dot_stored(&sb) - expected).abs() < 1e-5);
        assert!((sa.dot_dense(&b) - expected).abs() < 1e-5);
        let da = StoredVector::Dense(a.into());
        assert!((da.dot_stored(&sb) - expected).abs() < 1e-5);
    }

    /// A search for a stored vector finds that one first, with a similarity of
    /// one.
    #[test]
    fn finds_an_exact_match_first() {
        let mut rng = Lcg(11);
        let data: Vec<_> = (0..500).map(|_| dense(&mut rng, 32)).collect();
        let mut index = Hnsw::new(32);
        for v in &data {
            index.insert(v).unwrap();
        }
        for i in (0..500).step_by(37) {
            let got = index.search(&data[i], 1, 50);
            assert_eq!(got[0].0, i as u32);
            assert!((got[0].1 - 1.0).abs() < 1e-4);
        }
    }

    /// On dense vectors at least nine of ten true neighbors are found.
    #[test]
    fn recall_on_dense_vectors() {
        let mut rng = Lcg(42);
        let data: Vec<_> = (0..2000).map(|_| dense(&mut rng, 48)).collect();
        let queries: Vec<_> = (0..30).map(|_| dense(&mut rng, 48)).collect();
        let r = recall(&data, &queries, 200);
        assert!(r >= 0.90, "recall was {r}");
    }

    /// The same on vectors that look like hashed text, with almost all zeros.
    #[test]
    fn recall_on_hashed_text_vectors() {
        let mut rng = Lcg(7);
        let data: Vec<_> = (0..2000).map(|i| sparse(&mut rng, i % 60)).collect();
        let queries: Vec<_> = (0..30).map(|i| sparse(&mut rng, i % 60)).collect();
        let r = recall(&data, &queries, 200);
        assert!(r >= 0.90, "recall was {r}");
    }

    /// 300 copies of one vector neither hide the others nor get lost
    /// themselves.
    #[test]
    fn duplicates_do_not_trap_the_search() {
        let mut rng = Lcg(5);
        let repeated = dense(&mut rng, 32);
        let mut data = vec![repeated; 300];
        data.extend((0..300).map(|_| dense(&mut rng, 32)));
        let mut index = Hnsw::new(32);
        for v in &data {
            index.insert(v).unwrap();
        }
        let found = (300..600)
            .filter(|&i| index.search(&data[i], 1, 100)[0].0 == i as u32)
            .count();
        assert!(found >= 290, "found {found} of 300");
        // Every copy is still reachable as its own item.
        let copies = index.search(&data[0], 300, 100);
        assert_eq!(copies.len(), 300);
        assert!(copies.iter().all(|(item, _)| *item < 300));
    }

    /// The same with 300 vectors that are almost equal, which do not share a
    /// node.
    #[test]
    fn near_duplicates_do_not_trap_the_search() {
        let mut rng = Lcg(6);
        let base = dense(&mut rng, 32);
        let mut data: Vec<_> = (0..300)
            .map(|_| {
                normalize(
                    base.iter()
                        .map(|x| x + (rng.unit() - 0.5) * 0.002)
                        .collect(),
                )
            })
            .collect();
        data.extend((0..300).map(|_| dense(&mut rng, 32)));
        let mut index = Hnsw::new(32);
        for v in &data {
            index.insert(v).unwrap();
        }
        let found = (300..600)
            .filter(|&i| index.search(&data[i], 1, 100)[0].0 == i as u32)
            .count();
        assert!(found >= 290, "found {found} of 300");
    }

    /// The same vectors in the same order give the same answers.
    #[test]
    fn same_input_gives_same_graph() {
        let mut rng = Lcg(9);
        let data: Vec<_> = (0..400).map(|_| dense(&mut rng, 24)).collect();
        let build = || {
            let mut index = Hnsw::new(24);
            for v in &data {
                index.insert(v).unwrap();
            }
            index
        };
        let (mut a, mut b) = (build(), build());
        for q in data.iter().take(20) {
            assert_eq!(a.search(q, 10, 40), b.search(q, 10, 40));
        }
    }
}

// END OF FILE
