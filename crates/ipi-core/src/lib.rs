use std::vec;

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub mod car;
pub mod clustering;

pub fn version_note() -> &'static str {
    "ipi-core scaffold"
}
fn task_prefix(data_type: &str) -> &'static str {
    if data_type == "doc" {
        "search_document"
    } else {
        "search_query"
    }
}

fn tokenize(
    tokenizer: &tokenizers::Tokenizer,
    data_type: &str,
    text: &str,
) -> tokenizers::Result<(Vec<i64>, Vec<i64>, Vec<i64>)> {
    let encoding = tokenizer.encode(format!("{}: {text}", task_prefix(data_type)), true)?;
    let n = encoding.get_ids().len().min(MAX_TOKENS);
    let ids = encoding.get_ids()[..n].iter().map(|&x| x as i64).collect();
    let mask = encoding.get_attention_mask()[..n]
        .iter()
        .map(|&x| x as i64)
        .collect();
    let types = encoding.get_type_ids()[..n]
        .iter()
        .map(|&x| x as i64)
        .collect();
    Ok((ids, mask, types))
}

fn pool_and_quantize(data: &[f32], seq: usize, width: usize, mask: &[i64]) -> Vec<i32> {
    let mut pooled = vec![0f32; width];
    let mut count = 0f32;
    for (t, &m) in mask.iter().enumerate().take(seq) {
        if m != 0 {
            let off = t * width;
            for (p, v) in pooled.iter_mut().zip(&data[off..off + width]) {
                *p += *v;
            }
            count += 1.0;
        }
    }
    for v in &mut pooled {
        *v /= count;
    }

    let norm = pooled.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in &mut pooled {
            *x /= norm;
        }
    }

    pooled
        .iter()
        .map(|&x| ((x as f64) * 1_000_000.0).round() as i64 as i32)
        .collect()
}

pub const DIM: usize = 768;

/// Maximum tokens fed to the model. Nomic supports more, but attention is
/// O(seq^2); long documents otherwise exhaust memory (notably in wasm).
pub const MAX_TOKENS: usize = 512;

/// Default shard byte cap (~50 MB, from the whitepaper).
pub const SHARD_MAX_BYTES: usize = 50 * 1000 * 1000;

/// Target characters per chunk when indexing long documents.
pub const CHUNK_CHARS: usize = 1_800;
/// Overlap between consecutive chunks (characters).
pub const CHUNK_OVERLAP: usize = 200;

/// Split `text` into overlapping character windows. Long documents are indexed
/// as multiple chunks so each stays within [`MAX_TOKENS`].
pub const SNIPPET_BYTES: usize = 400;

/// Truncate to at most [`SNIPPET_BYTES`] bytes on a char boundary.
pub fn snippet_for(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if out.len() + ch.len_utf8() > SNIPPET_BYTES {
            break;
        }
        out.push(ch);
    }
    out
}

/// Byte ranges (`start..end`) of overlapping chunks, always on char boundaries.
pub fn chunk_spans(text: &str, max_chars: usize, overlap: usize) -> Vec<(usize, usize)> {
    if max_chars == 0 {
        return Vec::new();
    }
    let boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    if boundaries.len() <= max_chars {
        return vec![(0, text.len())];
    }

    let step = max_chars.saturating_sub(overlap).max(1);
    let mut spans = Vec::new();
    let mut start = 0;
    while start < boundaries.len() {
        let end = (start + max_chars).min(boundaries.len());
        let start_byte = boundaries[start];
        let end_byte = if end == boundaries.len() {
            text.len()
        } else {
            boundaries[end]
        };
        spans.push((start_byte, end_byte));
        if end == boundaries.len() {
            break;
        }
        start += step;
    }
    spans
}

pub fn chunk_text(text: &str, max_chars: usize, overlap: usize) -> Vec<String> {
    chunk_spans(text, max_chars, overlap)
        .into_iter()
        .map(|(start, end)| text[start..end].to_string())
        .collect()
}

fn dot(a: &[i32], b: &[i32]) -> i64 {
    a.iter().zip(b).map(|(&x, &y)| x as i64 * y as i64).sum()
}

/// k-th best document score seen so far (used for document-level pruning).
fn kth_document_score(
    best: &std::collections::HashMap<&str, (&DocEntry, i64)>,
    k: usize,
) -> Option<i64> {
    if k == 0 || best.len() < k {
        return None;
    }
    let mut scores: Vec<i64> = best.values().map(|(_, score)| *score).collect();
    scores.sort_unstable_by(|a, b| b.cmp(a));
    scores.get(k - 1).copied()
}

/// Serialized-size estimate for one entry (bincode fixed-int encoding).
fn entry_bytes(entry: &DocEntry) -> usize {
    // 128 fixed bytes: doc_id len + 64 byte hash, chunk fields (8),
    // start/end (16), and the title/path/snippet/vector length prefixes (32).
    128 + entry.title.len() + entry.path.len() + entry.snippet.len() + entry.vector.len() * 4
}

/// Serialized-size estimate for an empty shard with the given centroid.
fn shard_base_size(centroid: &[i32]) -> usize {
    // dim * 4 bytes per i32 + 8 byte shard.size + 8 byte centroid.len
    // + 8 byte entries_vec.len + 4 byte shard_id + 8 byte max_size
    // + 8 byte radius + 136 byte margin.
    centroid.len() * 4 + 24 + 156
}

/// Max cosine distance (`UNIT_SQ - dot`) from `centroid` to any member.
fn shard_radius(centroid: &[i32], entries: &[DocEntry]) -> i64 {
    entries
        .iter()
        .map(|entry| (clustering::UNIT_SQ - dot(centroid, &entry.vector)).max(0))
        .max()
        .unwrap_or(0)
}

/// Split an oversized shard into two, using `clusterer` and a deterministic
/// fallback when the split does not actually separate the entries.
fn split_shard(
    shard: Shard,
    clusterer: &dyn clustering::Clusterer,
    ids: &mut ShardIds,
) -> Vec<Shard> {
    if shard.entries.len() < 2 {
        return vec![shard];
    }
    let max_size = shard.max_size;
    let entry_vectors: Vec<clustering::Vector> = shard
        .entries
        .iter()
        .map(|entry| entry.vector.clone())
        .collect();

    let metas = clusterer.split(&entry_vectors);
    let centroids: Vec<clustering::Centroid> = metas.iter().map(|m| m.centroid.clone()).collect();
    if centroids.len() < 2 {
        return split_in_half(shard.entries, max_size, ids);
    }

    let mut buckets: Vec<Vec<DocEntry>> = vec![Vec::new(); centroids.len()];
    for entry in shard.entries {
        let target = clustering::nearest_centroid(&centroids, &entry.vector).unwrap_or(0);
        if let Some(bucket) = buckets.get_mut(target) {
            bucket.push(entry);
        }
    }

    // If one child would be empty, the split did not separate anything.
    if buckets.iter().any(|bucket| bucket.is_empty()) {
        let entries: Vec<DocEntry> = buckets.into_iter().flatten().collect();
        return split_in_half(entries, max_size, ids);
    }

    metas
        .iter()
        .zip(buckets)
        .map(|(meta, entries)| {
            let centroid = meta.centroid.vector.clone();
            let mut child = Shard {
                shard_id: ids.allocate(),
                size: shard_base_size(&centroid),
                max_size,
                radius: 0,
                centroid,
                entries: Vec::new(),
            };
            for entry in entries {
                child.size += entry_bytes(&entry);
                child.entries.push(entry);
            }
            child.radius = shard_radius(&child.centroid, &child.entries);
            child
        })
        .collect()
}

/// Deterministic fallback: sort by document/chunk and split into two halves.
fn split_in_half(mut entries: Vec<DocEntry>, max_size: usize, ids: &mut ShardIds) -> Vec<Shard> {
    entries.sort_by(|a, b| {
        a.doc_id
            .cmp(&b.doc_id)
            .then(a.chunk_index.cmp(&b.chunk_index))
    });
    let mid = entries.len() / 2;
    let right = entries.split_off(mid);
    let left = entries;

    [left, right]
        .into_iter()
        .map(|part| {
            let vectors: Vec<clustering::Vector> =
                part.iter().map(|entry| entry.vector.clone()).collect();
            let centroid = clustering::mean_vector(&vectors);
            let mut child = Shard {
                shard_id: ids.allocate(),
                size: shard_base_size(&centroid),
                max_size,
                radius: 0,
                centroid,
                entries: Vec::new(),
            };
            for entry in part {
                child.size += entry_bytes(&entry);
                child.entries.push(entry);
            }
            child.radius = shard_radius(&child.centroid, &child.entries);
            child
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocEntry {
    pub doc_id: String,
    pub title: String,
    pub path: String,
    pub chunk_index: u32,
    pub chunk_total: u32,
    pub start: usize,
    pub end: usize,
    pub snippet: String,
    pub vector: Vec<i32>,
}

/// A storage partition that holds exactly one cell (its centroid + entries).
///
/// The cell metadata is bundled into the shard so retrieval never has to go
/// through an extra `cells` list: a shard *is* one cell.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shard {
    pub shard_id: u32,
    pub size: usize,
    pub max_size: usize,
    /// Max cosine distance (`UNIT_SQ - dot`) from the centroid to any member.
    pub radius: i64,
    pub centroid: Vec<i32>,
    pub entries: Vec<DocEntry>,
}

/// One shard's probe decision during a search.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProbeStats {
    pub shard: usize,
    pub centroid_score: i64,
    pub radius: i64,
    /// Upper bound on any member's score: `centroid_score + radius`.
    pub upper: i64,
    pub entries: usize,
    /// False when the radius bound ruled this shard out.
    pub scanned: bool,
}

/// Instrumentation for one search: what was probed, scanned, and pruned.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SearchStats {
    pub shards_total: usize,
    pub entries_total: usize,
    pub probes: Vec<ProbeStats>,
    pub shards_probed: usize,
    pub shards_scanned: usize,
    pub shards_pruned: usize,
    pub entries_scanned: usize,
}

impl SearchStats {
    pub fn shards_probed(&self) -> usize {
        self.shards_probed
    }
}

struct ShardIds {
    next: u32,
}

impl ShardIds {
    fn new(next: u32) -> Self {
        Self { next }
    }

    fn allocate(&mut self) -> u32 {
        let id = self.next;
        self.next = self.next.checked_add(1).expect("shard id overflow");
        id
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Index {
    pub version: u32,
    pub model: String,
    pub dim: usize,
    pub shards: Vec<Shard>,
}

impl Default for Index {
    fn default() -> Self {
        Self::new()
    }
}

impl Index {
    pub fn new() -> Self {
        Self {
            version: 6,
            model: "nomic-embed-text-v1.5-fp32".to_string(),
            dim: DIM,
            shards: Vec::new(),
        }
    }

    /// Iterate over every entry across all shards.
    pub fn entries(&self) -> impl Iterator<Item = &DocEntry> {
        self.shards.iter().flat_map(|shard| shard.entries.iter())
    }

    /// Append an entry to the default (k=1) shard/cell.
    ///
    /// Clustered builds construct `Shard` values directly (see
    /// `build_index_clustered`); this remains the simple append path.
    fn push_entry(&mut self, entry: DocEntry) {
        let entry_size = entry_bytes(&entry);
        if self.shards.is_empty() {
            let new_centroid = entry.vector.clone();
            self.shards.push(Shard {
                shard_id: 0,
                size: shard_base_size(&new_centroid),
                // 50 MB shard cap (governance parameter later).
                max_size: SHARD_MAX_BYTES,
                radius: 0,
                centroid: new_centroid,
                entries: Vec::new(),
            });
        }

        let mut target = 0usize;
        let mut best_score = i64::MIN;
        for (index, shard) in self.shards.iter().enumerate() {
            let score = dot(&shard.centroid, &entry.vector);
            if score > best_score {
                best_score = score;
                target = index;
            }
        }

        let distance =
            (clustering::UNIT_SQ - dot(&self.shards[target].centroid, &entry.vector)).max(0);
        self.shards[target].size += entry_size;
        self.shards[target].radius = self.shards[target].radius.max(distance);
        self.shards[target].entries.push(entry);

        if self.shards[target].size > self.shards[target].max_size
            && self.shards[target].entries.len() >= 2
        {
            let next = self
                .shards
                .iter()
                .map(|shard| shard.shard_id)
                .max()
                .unwrap_or(0)
                .checked_add(1)
                .expect("shard id overflow");
            let mut ids = ShardIds::new(next);
            let shard = self.shards.remove(target);
            let children = split_shard(shard, &clustering::FixedPointKMeans::default(), &mut ids);
            self.shards.splice(target..target, children);
        }
    }

    pub fn add(&mut self, title: impl Into<String>, bytes: &[u8], vector: Vec<i32>) {
        let text = String::from_utf8_lossy(bytes);
        self.push_entry(DocEntry {
            doc_id: hex::encode(Sha256::digest(bytes)),
            title: title.into(),
            path: String::new(),
            chunk_index: 0,
            chunk_total: 1,
            start: 0,
            end: bytes.len(),
            snippet: snippet_for(&text),
            vector,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_chunk(
        &mut self,
        title: &str,
        path: &str,
        doc_bytes: &[u8],
        chunk_index: u32,
        chunk_total: u32,
        start: usize,
        end: usize,
        snippet: &str,
        vector: Vec<i32>,
    ) {
        self.push_entry(DocEntry {
            doc_id: hex::encode(Sha256::digest(doc_bytes)),
            title: title.to_string(),
            path: path.to_string(),
            chunk_index,
            chunk_total,
            start,
            end,
            snippet: snippet_for(snippet),
            vector,
        });
    }

    /// Replace the shard layout (used by clustered builds).
    pub fn set_shards(&mut self, shards: Vec<Shard>) {
        self.shards = shards;
    }

    /// Reorganize the current entries into `k` deterministic k-means cells.
    ///
    /// Portable (native and wasm): no filesystem access, only the stored
    /// vectors. Returns the resulting number of cells.
    pub fn cluster(&mut self, k: usize) -> usize {
        let old = std::mem::take(&mut self.shards);
        let entries: Vec<DocEntry> = old.into_iter().flat_map(|shard| shard.entries).collect();
        self.shards = cluster_entries(entries, k, &clustering::FixedPointKMeans::default());
        self.cell_count()
    }

    /// Number of cells across all shards (one cell per shard).
    pub fn cell_count(&self) -> usize {
        self.shards.len()
    }

    pub fn len(&self) -> usize {
        self.entries().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Shard indices ordered by centroid similarity, limited to `probes`.
    ///
    /// `probes` is the multi-probe knob: how many cells to consider. `0` probes
    /// every shard (exact).
    pub fn probe_shards(&self, query: &[i32], probes: usize) -> Vec<usize> {
        let mut scored: Vec<(usize, i64)> = self
            .shards
            .iter()
            .enumerate()
            .map(|(index, shard)| (index, dot(&shard.centroid, query)))
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let probes = if probes == 0 {
            scored.len()
        } else {
            probes.min(scored.len())
        };
        scored
            .into_iter()
            .take(probes)
            .map(|(index, _)| index)
            .collect()
    }

    /// Chunk-level search over the top-`probes` shards, pruning by radius.
    ///
    /// `probes == 0` probes every shard (exact). Returns per-shard probe
    /// decisions for clients that want to display the pruning.
    pub fn search_probed_with_stats(
        &self,
        query: &[i32],
        k: usize,
        probes: usize,
    ) -> (Vec<(&DocEntry, i64)>, SearchStats) {
        let mut stats = SearchStats {
            shards_total: self.shards.len(),
            entries_total: self.len(),
            ..SearchStats::default()
        };
        if k == 0 || self.shards.is_empty() {
            return (Vec::new(), stats);
        }

        let mut top: Vec<(&DocEntry, i64)> = Vec::new();

        for index in self.probe_shards(query, probes) {
            let shard = &self.shards[index];
            let centroid_score = dot(&shard.centroid, query);
            // Cosine-distance bound: dot(q, centroid) + radius.
            let upper = centroid_score.saturating_add(shard.radius);
            let pruned = top.len() >= k && upper < top[k - 1].1;

            stats.probes.push(ProbeStats {
                shard: index,
                centroid_score,
                radius: shard.radius,
                upper,
                entries: shard.entries.len(),
                scanned: !pruned,
            });
            if pruned {
                stats.shards_pruned += 1;
                continue;
            }
            stats.shards_scanned += 1;
            stats.entries_scanned += shard.entries.len();

            for entry in &shard.entries {
                top.push((entry, dot(&entry.vector, query)));
            }
            top.sort_by(|a, b| {
                b.1.cmp(&a.1)
                    .then(a.0.doc_id.cmp(&b.0.doc_id))
                    .then(a.0.chunk_index.cmp(&b.0.chunk_index))
            });
            top.truncate(k);
        }

        stats.shards_probed = stats.probes.len();
        (top, stats)
    }

    /// Chunk-level search over the top-`probes` shards, pruning by radius.
    pub fn search_probed(&self, query: &[i32], k: usize, probes: usize) -> Vec<(&DocEntry, i64)> {
        self.search_probed_with_stats(query, k, probes).0
    }

    /// One hit per document over the top-`probes` shards, pruning by radius.
    ///
    /// `probes == 0` probes every shard (exact). Returns per-shard probe
    /// decisions for clients that want to display the pruning.
    pub fn search_documents_with_stats(
        &self,
        query: &[i32],
        k: usize,
        probes: usize,
    ) -> (Vec<(&DocEntry, i64)>, SearchStats) {
        let mut stats = SearchStats {
            shards_total: self.shards.len(),
            entries_total: self.len(),
            ..SearchStats::default()
        };
        if k == 0 || self.shards.is_empty() {
            return (Vec::new(), stats);
        }

        let mut best: std::collections::HashMap<&str, (&DocEntry, i64)> =
            std::collections::HashMap::new();

        for index in self.probe_shards(query, probes) {
            let shard = &self.shards[index];
            let centroid_score = dot(&shard.centroid, query);
            // Cosine-distance bound: dot(q, centroid) + radius.
            let upper = centroid_score.saturating_add(shard.radius);

            let threshold = kth_document_score(&best, k).unwrap_or(i64::MIN);
            let pruned = upper < threshold;

            stats.probes.push(ProbeStats {
                shard: index,
                centroid_score,
                radius: shard.radius,
                upper,
                entries: shard.entries.len(),
                scanned: !pruned,
            });
            if pruned {
                stats.shards_pruned += 1;
                continue;
            }
            stats.shards_scanned += 1;
            stats.entries_scanned += shard.entries.len();

            for entry in &shard.entries {
                let score = dot(&entry.vector, query);
                best.entry(entry.doc_id.as_str())
                    .and_modify(|current| {
                        if score > current.1 {
                            *current = (entry, score);
                        }
                    })
                    .or_insert((entry, score));
            }
        }

        let mut hits: Vec<_> = best.into_values().collect();
        hits.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.doc_id.cmp(&b.0.doc_id)));
        hits.truncate(k);
        stats.shards_probed = stats.probes.len();
        (hits, stats)
    }

    /// One hit per document over the top-`probes` shards, pruning by radius.
    pub fn search_documents_probed(
        &self,
        query: &[i32],
        k: usize,
        probes: usize,
    ) -> Vec<(&DocEntry, i64)> {
        self.search_documents_with_stats(query, k, probes).0
    }

    /// Exact chunk search: probes every shard.
    pub fn search(&self, query: &[i32], k: usize) -> Vec<(&DocEntry, i64)> {
        self.search_probed(query, k, 0)
    }

    /// Exact document search: probes every shard.
    pub fn search_documents(&self, query: &[i32], k: usize) -> Vec<(&DocEntry, i64)> {
        self.search_documents_probed(query, k, 0)
    }

    pub fn to_bytes(&self) -> std::result::Result<Vec<u8>, bincode::Error> {
        bincode::serialize(self)
    }

    pub fn from_bytes(bytes: &[u8]) -> std::result::Result<Self, bincode::Error> {
        bincode::deserialize(bytes)
    }
}

/// Group `entries` into `k` deterministic k-means cells inside one shard.
///
/// This is the portable cluster step used by both the native build and the wasm
/// client: it operates only on stored vectors, never the filesystem.
/// Group `entries` into one shard per k-means cell, splitting any shard that
/// exceeds its size cap until everything fits.
///
/// `k` requests up to `k` k-means cells. If those shards cannot hold the data
/// under the size cap, `k` is ignored and the builder uses the minimum number of
/// shards needed.
pub fn cluster_entries(
    entries: Vec<DocEntry>,
    k: usize,
    clusterer: &dyn clustering::Clusterer,
) -> Vec<Shard> {
    if entries.is_empty() {
        return Vec::new();
    }

    let mut ids = ShardIds::new(0);

    let vectors: Vec<clustering::Vector> =
        entries.iter().map(|entry| entry.vector.clone()).collect();
    let clustered = clusterer.build(&vectors, k.max(1));

    let mut shards: Vec<Shard> = clustered
        .iter()
        .map(|meta| {
            let centroid = meta.centroid.vector.clone();
            Shard {
                shard_id: ids.allocate(),
                size: shard_base_size(&centroid),
                max_size: SHARD_MAX_BYTES,
                radius: 0,
                centroid,
                entries: Vec::new(),
            }
        })
        .collect();

    // Degenerate clusterer output: keep one shard so no entry is dropped.
    if shards.is_empty() {
        let centroid = clustering::mean_vector(&vectors);
        shards.push(Shard {
            shard_id: ids.allocate(),
            size: shard_base_size(&centroid),
            max_size: SHARD_MAX_BYTES,
            radius: 0,
            centroid,
            entries: Vec::new(),
        });
    }

    let centroids: Vec<clustering::Centroid> =
        clustered.iter().map(|meta| meta.centroid.clone()).collect();
    for entry in entries {
        let target = clustering::nearest_centroid(&centroids, &entry.vector).unwrap_or(0);
        if let Some(shard) = shards.get_mut(target) {
            shard.size += entry_bytes(&entry);
            shard.entries.push(entry);
        }
    }

    for shard in &mut shards {
        shard.radius = shard_radius(&shard.centroid, &shard.entries);
    }

    // Split oversized shards until every shard fits (or cannot be split).
    let mut queue = VecDeque::from(shards);
    let mut packed: Vec<Shard> = Vec::new();
    while let Some(shard) = queue.pop_front() {
        if shard.size <= shard.max_size || shard.entries.len() < 2 {
            packed.push(shard);
            continue;
        }
        let children = split_shard(shard, clusterer, &mut ids);
        for child in children.into_iter().rev() {
            queue.push_front(child);
        }
    }

    packed
}

#[cfg(not(target_family = "wasm"))]
mod native {

    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    use sha2::{Digest, Sha256};

    use crate::DocEntry;

    use super::{pool_and_quantize, tokenize};

    use ort::value::Tensor;
    use ort::{
        environment::Environment,
        session::{
            Session,
            builder::{GraphOptimizationLevel, SessionBuilder},
        },
    };

    pub const DEFAULT_MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/models/nomic-embed-text-v1.5-fp32.onnx"
    );

    pub const DEFAULT_TOKENIZER_PATH: &str =
        concat!(env!("CARGO_MANIFEST_DIR"), "/models/tokenizer.json");

    #[cfg(target_os = "windows")]
    pub const DEFAULT_ORT_DYLIB_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/models/onnxruntime/onnxruntime.dll"
    );

    #[cfg(not(target_os = "windows"))]
    pub const DEFAULT_ORT_DYLIB_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/models/onnxruntime/libonnxruntime.so"
    );

    #[cfg(target_os = "windows")]
    const ORT_LIB: &str = "onnxruntime.dll";

    #[cfg(not(target_os = "windows"))]
    const ORT_LIB: &str = "libonnxruntime.so";

    fn resolve(env_key: &str, rel: &str, default: &str) -> PathBuf {
        if let Ok(path) = std::env::var(env_key) {
            return PathBuf::from(path);
        }
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf));
        if let Some(dir) = exe_dir {
            let flat = Path::new(rel)
                .file_name()
                .map(|name| dir.join(name))
                .unwrap_or_else(|| dir.join(rel));
            for candidate in [dir.join(rel), flat] {
                if candidate.exists() {
                    return candidate;
                }
            }
        }
        PathBuf::from(default)
    }

    pub fn model_path() -> PathBuf {
        resolve(
            "IPI_MODEL_PATH",
            "models/nomic-embed-text-v1.5-fp32.onnx",
            DEFAULT_MODEL_PATH,
        )
    }

    pub fn tokenizer_path() -> PathBuf {
        resolve(
            "IPI_TOKENIZER_PATH",
            "models/tokenizer.json",
            DEFAULT_TOKENIZER_PATH,
        )
    }

    pub fn ort_dylib_path() -> PathBuf {
        resolve(
            "ORT_DYLIB_PATH",
            &format!("models/onnxruntime/{ORT_LIB}"),
            DEFAULT_ORT_DYLIB_PATH,
        )
    }

    static ENV: OnceLock<Environment> = OnceLock::new();

    fn environment() -> Result<&'static Environment> {
        if let Some(env) = ENV.get() {
            return Ok(env);
        }
        let env = ort::init_from(ort_dylib_path())?.build()?;
        Ok(ENV.get_or_init(|| env))
    }

    pub struct EmbeddingModel {
        session: Session,
        tokenizer: tokenizers::Tokenizer,
    }

    impl EmbeddingModel {
        pub fn load(path: impl AsRef<Path>) -> Result<Self> {
            let env = environment()?;
            let session = Session::builder(env)?
                .with_optimization_level(GraphOptimizationLevel::Level3)?
                .with_intra_threads(4)?
                .commit_from_file(path)?;
            let tokenizer =
                tokenizers::Tokenizer::from_file(tokenizer_path()).map_err(Error::from)?;
            Ok(Self { session, tokenizer })
        }

        pub fn load_default() -> Result<Self> {
            Self::load(model_path())
        }

        pub fn embed(&mut self, data_type: &str, text: &str) -> Result<Vec<i32>> {
            let (ids, mask, types) = tokenize(&self.tokenizer, data_type, text)?;

            let shape = vec![1_i64, ids.len() as i64];
            let input_ids = Tensor::from_array((shape.clone(), ids))?;
            let attention_mask = Tensor::from_array((shape.clone(), mask.clone()))?;
            let type_ids = Tensor::from_array((shape, types))?;

            let outputs = self.session.run(ort::inputs![
                "input_ids" => input_ids,
                "attention_mask" => attention_mask,
                "token_type_ids" => type_ids,
            ])?;

            let (out_shape, data) = outputs["last_hidden_state"].try_extract_tensor::<f32>()?;
            let seq = out_shape[1] as usize;
            let width = out_shape[2] as usize;

            Ok(pool_and_quantize(data, seq, width, &mask))
        }
    }

    #[derive(Debug)]
    pub enum Error {
        Ort(ort::Error),
        OrtDynamic(ort::LoadDynamicError),
        Tokenizer(tokenizers::Error),
    }

    impl std::fmt::Display for Error {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Error::Ort(e) => std::fmt::Display::fmt(e, f),
                Error::OrtDynamic(e) => std::fmt::Display::fmt(e, f),
                Error::Tokenizer(e) => std::fmt::Display::fmt(e, f),
            }
        }
    }

    impl std::error::Error for Error {}

    impl From<ort::Error> for Error {
        fn from(e: ort::Error) -> Self {
            Error::Ort(e)
        }
    }

    impl From<ort::LoadDynamicError> for Error {
        fn from(e: ort::LoadDynamicError) -> Self {
            Error::OrtDynamic(e)
        }
    }

    impl From<ort::Error<SessionBuilder>> for Error {
        fn from(e: ort::Error<SessionBuilder>) -> Self {
            Error::Ort(e.into())
        }
    }

    impl From<tokenizers::Error> for Error {
        fn from(e: tokenizers::Error) -> Self {
            Error::Tokenizer(e)
        }
    }

    pub type Result<T> = std::result::Result<T, Error>;

    #[derive(Debug)]
    pub enum EvalError {
        Io(std::io::Error),
        Embed(Error),
        Label(String),
    }

    impl std::fmt::Display for EvalError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                EvalError::Io(e) => std::fmt::Display::fmt(e, f),
                EvalError::Embed(e) => std::fmt::Display::fmt(e, f),
                EvalError::Label(msg) => f.write_str(msg),
            }
        }
    }

    impl std::error::Error for EvalError {}

    impl From<std::io::Error> for EvalError {
        fn from(e: std::io::Error) -> Self {
            EvalError::Io(e)
        }
    }

    impl From<Error> for EvalError {
        fn from(e: Error) -> Self {
            EvalError::Embed(e)
        }
    }

    pub type EvalResult<T> = std::result::Result<T, EvalError>;

    /// Heuristic for "is this a text file the model can embed?".
    ///
    /// Nomic's text model embeds UTF-8 text; binaries (images, archives,
    /// objects, models) are rejected by content, not by extension, so any text
    /// format (`.rs`, `.json`, `.toml`, `.csv`, `LICENSE`, …) is accepted.
    pub fn is_text_bytes(bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return false;
        }
        let mut suspicious = 0usize;
        for &b in bytes {
            if b == 0 {
                return false;
            }
            // Control bytes other than tab (9), LF (10), VT (11), FF (12), CR (13).
            if b < 0x09 || (0x0e..0x20).contains(&b) || b == 0x7f {
                suspicious += 1;
            }
        }
        // Tolerate a tiny amount of noise; reject when it looks binary.
        suspicious * 100 <= bytes.len()
    }

    fn collect_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
        fn visit(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let path = entry.path();
                let file_type = entry.file_type()?;
                if file_type.is_dir() {
                    visit(&path, out)?;
                } else if file_type.is_file() {
                    out.push(path);
                }
            }
            Ok(())
        }
        let mut paths = Vec::new();
        visit(dir, &mut paths)?;
        paths.sort();
        Ok(paths)
    }

    /// Read a file only if it looks like text; `None` means "skip (binary/empty)".
    fn read_text_file(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
        use std::io::Read;
        let mut file = std::fs::File::open(path)?;
        let mut sample = vec![0u8; 8192];
        let n = file.read(&mut sample)?;
        if n == 0 || !is_text_bytes(&sample[..n]) {
            return Ok(None);
        }
        sample.truncate(n);
        file.read_to_end(&mut sample)?;
        Ok(Some(sample))
    }

    /// Build a default (k=1) index from every text-compatible file under `dir`.
    ///
    /// This is one cell in one shard. For clustering, call
    /// [`build_index_clustered`] with a [`crate::clustering::Clusterer`].
    pub fn build_index(dir: &Path, model: &mut EmbeddingModel) -> EvalResult<super::Index> {
        build_index_clustered(dir, model, 1, &super::clustering::SingleCell)
    }

    /// Embed `dir`, cluster the vectors with `clusterer`, and group the result
    /// into cells within a shard.
    pub fn build_index_clustered(
        dir: &Path,
        model: &mut EmbeddingModel,
        k: usize,
        clusterer: &dyn super::clustering::Clusterer,
    ) -> EvalResult<super::Index> {
        let entries = collect_entries(dir, model)?;
        let mut index = super::Index::new();
        index.set_shards(super::cluster_entries(entries, k, clusterer));
        Ok(index)
    }

    /// Embed every text chunk under `dir` into `DocEntry` records.
    fn collect_entries(dir: &Path, model: &mut EmbeddingModel) -> EvalResult<Vec<DocEntry>> {
        let mut entries = Vec::new();
        for path in collect_files(dir)? {
            let Some(bytes) = read_text_file(&path)? else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            let title = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let spans = super::chunk_spans(&text, super::CHUNK_CHARS, super::CHUNK_OVERLAP);
            let total = spans.len() as u32;
            let path_label = path.to_string_lossy();
            for (i, (start, end)) in spans.iter().enumerate() {
                let chunk = &text[*start..*end];
                let vector = model.embed("doc", chunk)?;
                entries.push(DocEntry {
                    doc_id: hex::encode(Sha256::digest(&bytes)),
                    title: title.clone(),
                    path: path_label.to_string(),
                    chunk_index: i as u32,
                    chunk_total: total,
                    start: *start,
                    end: *end,
                    snippet: super::snippet_for(chunk),
                    vector,
                });
            }
        }
        Ok(entries)
    }

    /// Retrieval-quality evaluation over a small real corpus (the sample
    /// dataset fetched by `scripts/fetch-sample-corpus.sh`).
    ///
    /// Relevance is derived automatically: for an evenly spaced selection of
    /// documents, a short content-word query is built from each and the chunk
    /// that best matches it is the single relevant result. Recall is scored
    /// against the chunk-level ranking, so the correct chunk must be found.
    pub mod eval {
        use std::path::{Path, PathBuf};

        use super::{EmbeddingModel, EvalResult, build_index};

        /// Default number of documents sampled to produce queries.
        pub const DEFAULT_QUERIES: usize = 30;
        /// Content words taken from each document to form a query.
        pub const QUERY_TERMS: usize = 4;

        /// Per-query result: the derived query, its source document, and the
        /// 0-based rank of the relevant chunk (`None` = not found).
        #[derive(Debug, Clone)]
        pub struct RecallRow {
            pub query: String,
            pub expected: String,
            pub rank: Option<usize>,
        }

        #[derive(Debug, Clone)]
        pub struct RecallReport {
            pub doc_count: usize,
            pub chunk_count: usize,
            pub rows: Vec<RecallRow>,
        }

        impl RecallReport {
            /// Fraction of queries whose correct chunk ranks within the top `k`.
            pub fn recall_at(&self, k: usize) -> f64 {
                if self.rows.is_empty() {
                    return 0.0;
                }
                let hits = self
                    .rows
                    .iter()
                    .filter(|row| matches!(row.rank, Some(r) if r < k))
                    .count();
                hits as f64 / self.rows.len() as f64
            }
        }

        /// Workspace sample corpus (`data/sample`, or `IPI_SAMPLE_DIR`).
        pub fn default_sample_dir() -> PathBuf {
            if let Ok(dir) = std::env::var("IPI_SAMPLE_DIR") {
                return PathBuf::from(dir);
            }
            let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
            let candidate = manifest.join("..").join("..").join("data").join("sample");
            if candidate.is_dir() {
                candidate
            } else {
                PathBuf::from("data/sample")
            }
        }

        /// Simple English/SMS stopwords dropped from generated queries.
        const STOPWORDS: &[&str] = &[
            "the", "and", "for", "you", "your", "are", "was", "were", "have", "has", "had", "this",
            "that", "these", "those", "with", "from", "they", "them", "their", "there", "here",
            "what", "when", "where", "who", "how", "why", "will", "would", "can", "could",
            "should", "just", "get", "got", "out", "about", "into", "over", "after", "before",
            "not", "but", "all", "any", "some", "one", "two", "also", "very", "more", "most",
            "much", "many", "now", "than", "then", "been", "being", "does", "did", "doing", "done",
            "his", "her", "its", "our", "whom", "she", "him", "http", "www", "com", "dont", "cant",
            "wont", "youre", "thats", "pls", "plz", "okay",
        ];

        /// Build a query from a document's distinct content words.
        fn keyword_query(text: &str) -> Option<(String, Vec<String>)> {
            let mut seen = std::collections::HashSet::new();
            let mut terms = Vec::new();
            for raw in text.split(|c: char| !c.is_alphanumeric()) {
                let word = raw.to_lowercase();
                if word.len() < 3 || STOPWORDS.contains(&word.as_str()) {
                    continue;
                }
                if seen.insert(word.clone()) {
                    terms.push(word);
                    if terms.len() >= QUERY_TERMS {
                        break;
                    }
                }
            }
            if terms.len() < 2 {
                return None;
            }
            Some((terms.join(" "), terms))
        }

        /// Chunk(s) of a document that best match the query terms.
        fn best_chunks(text: &str, spans: &[(usize, usize)], terms: &[String]) -> Vec<u32> {
            let mut best = 0;
            let mut out = Vec::new();
            for (i, (start, end)) in spans.iter().enumerate() {
                let chunk = text[*start..*end].to_lowercase();
                let count = terms
                    .iter()
                    .filter(|term| chunk.contains(term.as_str()))
                    .count();
                if count == 0 {
                    continue;
                }
                if count > best {
                    best = count;
                    out.clear();
                    out.push(i as u32);
                } else if count == best {
                    out.push(i as u32);
                }
            }
            out
        }

        /// Build a chunk index over `sample_dir` and score `query_count` derived
        /// queries (evenly sampled across the documents).
        pub fn evaluate_sample(
            model: &mut EmbeddingModel,
            sample_dir: &Path,
            query_count: usize,
        ) -> EvalResult<RecallReport> {
            use std::collections::HashSet;

            let index = build_index(sample_dir, model)?;
            if index.is_empty() {
                return Err(crate::EvalError::Label(format!(
                    "no text documents found in {}",
                    sample_dir.display()
                )));
            }

            let doc_count = index
                .entries()
                .map(|entry| entry.doc_id.as_str())
                .collect::<HashSet<_>>()
                .len();
            let chunk_count = index.len();

            // Unique documents (title -> path); chunks of a doc share a path.
            let mut docs: Vec<(&str, &str)> = Vec::new();
            let mut seen = HashSet::new();
            for entry in index.entries() {
                if seen.insert(entry.title.as_str()) {
                    docs.push((entry.title.as_str(), entry.path.as_str()));
                }
            }
            docs.sort_unstable();

            let wanted = query_count.min(docs.len());
            let mut rows = Vec::with_capacity(wanted);
            for i in 0..wanted {
                let doc_idx = i * docs.len() / wanted;
                let (title, path) = docs[doc_idx];

                let bytes = std::fs::read(path)?;
                let text = String::from_utf8_lossy(&bytes);
                let Some((query, terms)) = keyword_query(&text) else {
                    continue;
                };

                // The chunk(s) best matching the query terms are relevant.
                let spans = crate::chunk_spans(&text, crate::CHUNK_CHARS, crate::CHUNK_OVERLAP);
                let mut targets = best_chunks(&text, &spans, &terms);
                if targets.is_empty() {
                    targets = (0..spans.len() as u32).collect();
                }

                let vector = model.embed("query", &query)?;
                let hits = index.search(&vector, chunk_count);
                let rank = hits.iter().position(|(entry, _)| {
                    entry.title == title && targets.contains(&entry.chunk_index)
                });

                rows.push(RecallRow {
                    query,
                    expected: title.to_string(),
                    rank,
                });
            }

            Ok(RecallReport {
                doc_count,
                chunk_count,
                rows,
            })
        }
    }
}

#[cfg(not(target_family = "wasm"))]
pub use native::*;

#[cfg(target_family = "wasm")]
mod web {
    use std::sync::OnceLock;

    use ort::{
        environment::Environment,
        session::{RunOptions, Session},
        value::Tensor,
    };
    use ort_web::{SyncDirection, ValueExt};

    use super::{pool_and_quantize, tokenize};

    static ENV: OnceLock<Environment> = OnceLock::new();

    async fn environment() -> Result<Environment> {
        if let Some(env) = ENV.get() {
            return Ok(env.clone());
        }
        let _ = ort::set_api(ort_web::api(ort_web::FEATURE_NONE).await?);
        let env = ort::init().with_telemetry(false).build()?;
        Ok(ENV.get_or_init(|| env).clone())
    }

    pub struct EmbeddingModel {
        session: Session,
        tokenizer: tokenizers::Tokenizer,
    }

    impl EmbeddingModel {
        pub async fn load(model_bytes: &[u8], tokenizer_bytes: &[u8]) -> Result<Self> {
            let env = environment().await?;
            let session = Session::builder(&env)?
                .commit_from_memory(model_bytes)
                .await?;
            let tokenizer =
                tokenizers::Tokenizer::from_bytes(tokenizer_bytes).map_err(Error::from)?;
            Ok(Self { session, tokenizer })
        }

        pub async fn embed(&mut self, data_type: &str, text: &str) -> Result<Vec<i32>> {
            let (ids, mask, types) = tokenize(&self.tokenizer, data_type, text)?;

            let shape = vec![1_i64, ids.len() as i64];
            let input_ids = Tensor::from_array((shape.clone(), ids))?;
            let attention_mask = Tensor::from_array((shape.clone(), mask.clone()))?;
            let type_ids = Tensor::from_array((shape, types))?;

            let options = RunOptions::new()?;
            let mut outputs = self
                .session
                .run_async(
                    ort::inputs![
                        "input_ids" => input_ids,
                        "attention_mask" => attention_mask,
                        "token_type_ids" => type_ids,
                    ],
                    &options,
                )
                .await?;

            let mut hidden = outputs
                .remove("last_hidden_state")
                .expect("missing `last_hidden_state` output");
            hidden.sync(SyncDirection::Rust).await?;
            let (out_shape, data) = hidden.try_extract_tensor::<f32>()?;

            let seq = out_shape[1] as usize;
            let width = out_shape[2] as usize;

            Ok(pool_and_quantize(data, seq, width, &mask))
        }
    }

    #[derive(Debug)]
    pub enum Error {
        Ort(ort::Error),
        Web(ort_web::Error),
        Tokenizer(tokenizers::Error),
    }

    impl std::fmt::Display for Error {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Error::Ort(e) => std::fmt::Display::fmt(e, f),
                Error::Web(e) => std::fmt::Display::fmt(e, f),
                Error::Tokenizer(e) => std::fmt::Display::fmt(e, f),
            }
        }
    }

    impl std::error::Error for Error {}

    impl From<ort::Error> for Error {
        fn from(e: ort::Error) -> Self {
            Error::Ort(e)
        }
    }

    impl From<ort_web::Error> for Error {
        fn from(e: ort_web::Error) -> Self {
            Error::Web(e)
        }
    }

    impl From<tokenizers::Error> for Error {
        fn from(e: tokenizers::Error) -> Self {
            Error::Tokenizer(e)
        }
    }

    pub type Result<T> = std::result::Result<T, Error>;
}

#[cfg(target_family = "wasm")]
pub use web::*;

#[cfg(test)]
mod tests {
    #[test]
    fn version_note_is_stable() {
        assert_eq!(super::version_note(), "ipi-core scaffold");
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn loads_and_embeds() {
        if !super::model_path().exists()
            || !super::tokenizer_path().exists()
            || !super::ort_dylib_path().exists()
        {
            eprintln!("model assets not present; skipping inference test");
            return;
        }

        let mut model = super::EmbeddingModel::load_default().expect("load model");
        let first = model.embed("query", "hello").expect("embed");
        let second = model.embed("query", "hello").expect("embed");

        assert_eq!(first.len(), 768);
        assert_eq!(first, second, "embedding should be deterministic");

        // Long input must be truncated rather than exhausting memory.
        let long = "word ".repeat(5_000);
        let long_vector = model.embed("doc", &long).expect("embed long input");
        assert_eq!(long_vector.len(), 768);
    }

    #[test]
    fn chunks_text() {
        let text = "a".repeat(super::CHUNK_CHARS * 2 + 50);
        let chunks = super::chunk_text(&text, super::CHUNK_CHARS, super::CHUNK_OVERLAP);
        assert!(chunks.len() > 1);
        assert!(
            chunks
                .iter()
                .all(|c| c.chars().count() <= super::CHUNK_CHARS)
        );
        assert!(chunks[0].starts_with('a'));

        assert_eq!(
            super::chunk_text("short", super::CHUNK_CHARS, 50),
            vec!["short"]
        );
    }

    #[test]
    fn index_search_and_roundtrip() {
        let mut index = super::Index::new();
        index.add("a.md", b"aaa", vec![1, 0, 0]);
        index.add("b.md", b"bbb", vec![0, 1, 0]);

        assert_eq!(index.len(), 2);
        assert_eq!(index.entries().next().unwrap().doc_id.len(), 64);
        assert!(!index.entries().next().unwrap().snippet.is_empty());

        let hits = index.search(&[1, 0, 0], 1);
        assert_eq!(hits[0].0.title, "a.md");

        let docs = index.search_documents(&[1, 0, 0], 2);
        assert_eq!(docs[0].0.title, "a.md");

        let bytes = index.to_bytes().expect("serialize");
        let restored = super::Index::from_bytes(&bytes).expect("deserialize");
        assert_eq!(restored.len(), 2);
        assert_eq!(restored.dim, super::DIM);
        assert_eq!(restored.version, 6);
    }

    #[test]
    fn snippets_are_bounded() {
        let text = "é".repeat(1_000);
        let snippet = super::snippet_for(&text);
        assert!(snippet.len() <= super::SNIPPET_BYTES);
        assert!(snippet.is_char_boundary(snippet.len()));
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn text_detection_accepts_any_text_and_rejects_binary() {
        // Any text format is embeddable, regardless of extension.
        assert!(super::is_text_bytes(
            b"# heading\nfn main() { println!(); }\n"
        ));
        assert!(super::is_text_bytes(
            b"{\"json\": true, \"n\": [1, 2, 3]}\n"
        ));
        assert!(super::is_text_bytes(b"Apache License\nVersion 2.0\n"));
        // Empty and binary content is skipped.
        assert!(!super::is_text_bytes(b""));
        assert!(!super::is_text_bytes(b"\x89PNG\r\n\x1a\n\x00\x00\x00"));
        assert!(!super::is_text_bytes(&[0xff, 0x00, 0x10, 0x20]));
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn golden_retrieval_unique_chunk() {
        if !super::model_path().exists()
            || !super::tokenizer_path().exists()
            || !super::ort_dylib_path().exists()
        {
            eprintln!("model assets not present; skipping golden retrieval test");
            return;
        }

        // A phrase that appears in exactly one chunk and is unrelated to other docs.
        const PHRASE: &str = "zqx 4711 calibration quasar";
        let filler = "sorting graph trees ".repeat(120);
        let docs: Vec<(&str, String)> = vec![
            ("gardening.md", "soil water sunlight ".repeat(120)),
            ("algorithms.md", format!("{filler}{PHRASE}{filler}")),
            ("cooking.md", "flour yeast oven ".repeat(120)),
        ];

        let mut model = super::EmbeddingModel::load_default().expect("load model");
        let mut index = super::Index::new();
        let mut planted = Vec::new();

        for (title, text) in &docs {
            let bytes = text.as_bytes();
            let spans = super::chunk_spans(text, super::CHUNK_CHARS, super::CHUNK_OVERLAP);
            let total = spans.len() as u32;
            for (i, (start, end)) in spans.iter().enumerate() {
                let chunk = &text[*start..*end];
                let vector = model.embed("doc", chunk).expect("embed doc");
                index.add_chunk(
                    title, title, bytes, i as u32, total, *start, *end, chunk, vector,
                );
                if chunk.contains(PHRASE) {
                    planted.push((*title, i as u32));
                }
            }
        }

        assert_eq!(planted.len(), 1, "phrase should live in exactly one chunk");
        let (title, chunk_index) = planted[0];

        let query = model.embed("query", PHRASE).expect("embed query");
        let hits = index.search_documents(&query, 2);
        assert!(hits.len() >= 2);
        assert_eq!(hits[0].0.title, title, "top hit should be the planted doc");
        assert_eq!(
            hits[0].0.chunk_index, chunk_index,
            "top hit should be the planted chunk"
        );

        let (top, second) = (hits[0].1, hits[1].1);
        assert!(top > second, "unique query should rank its chunk first");
        let margin = (top - second) as f64;
        assert!(
            margin > (top.abs() as f64) * 0.01,
            "expected a clear (>1%) margin, got {top} vs {second}"
        );
    }

    /// Retrieval quality on the small real sample corpus (chunk-level recall@k).
    ///
    /// The corpus is the UCI SMS Spam Collection subset fetched by
    /// `scripts/fetch-sample-corpus.sh`. Relevance is derived automatically: for
    /// an evenly spaced selection of documents, a short content-word query is
    /// built from each and the chunk that best matches it is the single relevant
    /// result. Recall is scored against the **chunk-level** ranking
    /// (`Index::search`), not the per-document rollup.
    ///
    /// The test skips if the corpus has not been fetched. Run with output
    /// visible via `cargo run -p ipi-cli -- eval`, or
    /// `cargo test -p ipi-core -- --nocapture`.
    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn index_cluster_rebuilds_cells_and_persists() {
        let mut index = super::Index::new();
        index.add("a.md", b"aaa", vec![10, 0, 0]);
        index.add("b.md", b"bbb", vec![0, 10, 0]);
        index.add("c.md", b"ccc", vec![9, 1, 0]);

        let cells = index.cluster(2);
        assert_eq!(cells, 2);
        assert_eq!(index.cell_count(), 2);
        assert_eq!(index.len(), 3);

        let hits = index.search(&[10, 0, 0], 1);
        assert_eq!(hits[0].0.title, "a.md");

        let bytes = index.to_bytes().expect("serialize");
        let restored = super::Index::from_bytes(&bytes).expect("deserialize");
        assert_eq!(restored.cell_count(), 2);
        assert_eq!(restored.len(), 3);
    }

    #[test]
    fn search_probed_all_matches_exact_search() {
        let mut index = super::Index::new();
        index.add("a", b"a", vec![10, 0, 0]);
        index.add("b", b"b", vec![0, 10, 0]);
        index.add("c", b"c", vec![0, 0, 10]);
        index.cluster(3);

        let query = [10, 0, 0];
        let exact = index.search(&query, 3);
        let probed = index.search_probed(&query, 3, index.shards.len());
        assert_eq!(exact.len(), probed.len());
        for (a, b) in exact.iter().zip(probed.iter()) {
            assert_eq!(a.0.title, b.0.title);
            assert_eq!(a.1, b.1);
        }

        let exact_docs = index.search_documents(&query, 3);
        let probed_docs = index.search_documents_probed(&query, 3, index.shards.len());
        assert_eq!(exact_docs.len(), probed_docs.len());
        for (a, b) in exact_docs.iter().zip(probed_docs.iter()) {
            assert_eq!(a.0.title, b.0.title);
            assert_eq!(a.1, b.1);
        }
        assert!(index.shards.iter().all(|shard| shard.radius >= 0));
    }

    #[test]
    fn search_stats_report_probing_and_pruning() {
        let unit = 1_000_000;
        let mut index = super::Index::new();
        index.add("a", b"a", vec![unit, 0, 0]);
        index.add("b", b"b", vec![0, unit, 0]);
        index.add("c", b"c", vec![0, 0, unit]);
        index.cluster(3);

        let (hits, chunk_stats) = index.search_probed_with_stats(&[unit, 0, 0], 1, 0);
        assert_eq!(hits[0].0.title, "a");
        assert_eq!(chunk_stats.shards_total, 3);
        assert_eq!(chunk_stats.shards_probed(), 3);
        assert_eq!(chunk_stats.shards_scanned, 1);
        assert_eq!(chunk_stats.shards_pruned, 2);
        assert_eq!(chunk_stats.entries_scanned, 1);
        assert_eq!(chunk_stats.entries_total, 3);
        assert!(!chunk_stats.probes[1].scanned);

        let (docs, doc_stats) = index.search_documents_with_stats(&[unit, 0, 0], 1, 0);
        assert_eq!(docs[0].0.title, "a");
        assert_eq!(doc_stats.shards_scanned, 1);
        assert_eq!(doc_stats.shards_pruned, 2);

        let (_, probed_stats) = index.search_probed_with_stats(&[unit, 0, 0], 1, 1);
        assert_eq!(probed_stats.shards_probed(), 1);
        assert_eq!(probed_stats.shards_scanned, 1);
    }

    #[test]
    fn clustered_index_bytes_are_reproducible() {
        let build = || {
            let mut index = super::Index::new();
            for (title, vector) in [
                ("a", vec![1_000_000, 0, 0]),
                ("b", vec![999_000, 44_000, 0]),
                ("c", vec![0, 1_000_000, 0]),
                ("d", vec![0, 999_000, 44_000]),
                ("e", vec![0, 0, 1_000_000]),
            ] {
                index.add(title, title.as_bytes(), vector);
            }
            index.cluster(2);
            index.to_bytes().expect("serialize")
        };

        assert_eq!(build(), build());
    }

    #[test]
    fn shard_radius_uses_cosine_distance() {
        let centroid = vec![1_000_000, 0, 0];
        let entries = vec![
            test_entry("1", vec![1_000_000, 0, 0]),
            test_entry("2", vec![0, 1_000_000, 0]),
        ];

        assert_eq!(
            super::shard_radius(&centroid, &entries),
            super::clustering::UNIT_SQ
        );
    }

    #[test]
    fn probe_shards_limits_and_finds_nearest() {
        let mut index = super::Index::new();
        index.add("a", b"a", vec![10, 0, 0]);
        index.add("b", b"b", vec![0, 10, 0]);
        index.add("c", b"c", vec![0, 0, 10]);
        index.cluster(3);

        let candidates = index.probe_shards(&[10, 0, 0], 1);
        assert_eq!(candidates.len(), 1);

        let hit = index.search_probed(&[10, 0, 0], 1, 1);
        assert_eq!(hit[0].0.title, "a");
    }

    fn test_entry(id: &str, vector: Vec<i32>) -> super::DocEntry {
        super::DocEntry {
            doc_id: id.to_string(),
            title: String::new(),
            path: String::new(),
            chunk_index: 0,
            chunk_total: 1,
            start: 0,
            end: 0,
            snippet: String::new(),
            vector,
        }
    }

    #[test]
    fn split_shard_recomputes_child_sizes() {
        let entries = vec![
            test_entry("a", vec![1_000_000, 0, 0]),
            test_entry("b", vec![1_000_000, 0, 0]),
            test_entry("c", vec![-1_000_000, 0, 0]),
            test_entry("d", vec![-1_000_000, 0, 0]),
        ];
        let shard = super::Shard {
            shard_id: 1,
            size: 0,
            max_size: super::SHARD_MAX_BYTES,
            radius: 0,
            centroid: vec![1_000_000, 0, 0],
            entries,
        };
        let mut ids = super::ShardIds::new(10);
        let children = super::split_shard(
            shard,
            &super::clustering::FixedPointKMeans::default(),
            &mut ids,
        );

        assert_eq!(children.len(), 2);
        assert_eq!(children.iter().map(|c| c.entries.len()).sum::<usize>(), 4);
        assert!(children.iter().all(|c| !c.entries.is_empty()));
        assert_eq!(children[0].shard_id, 10);
        assert_eq!(children[1].shard_id, 11);
        for child in &children {
            let expected = super::shard_base_size(&child.centroid)
                + child.entries.iter().map(super::entry_bytes).sum::<usize>();
            assert_eq!(child.size, expected);
        }
    }

    #[test]
    fn split_shard_falls_back_for_identical_vectors() {
        let entries = (0..4)
            .map(|i| test_entry(&i.to_string(), vec![1_000_000, 0, 0]))
            .collect();
        let shard = super::Shard {
            shard_id: 1,
            size: 0,
            max_size: super::SHARD_MAX_BYTES,
            radius: 0,
            centroid: vec![1_000_000, 0, 0],
            entries,
        };
        let mut ids = super::ShardIds::new(0);
        let children = super::split_shard(
            shard,
            &super::clustering::FixedPointKMeans::default(),
            &mut ids,
        );

        assert_eq!(children.len(), 2);
        assert!(children.iter().all(|c| c.entries.len() == 2));
    }

    #[test]
    fn recall_at_k_sample_corpus() {
        if !super::model_path().exists()
            || !super::tokenizer_path().exists()
            || !super::ort_dylib_path().exists()
        {
            eprintln!("model assets not present; skipping recall@k test");
            return;
        }

        let sample_dir = super::eval::default_sample_dir();
        if !sample_dir.is_dir() {
            eprintln!(
                "data/sample not present; run ./scripts/fetch-sample-corpus.sh; skipping recall@k test"
            );
            return;
        }

        let mut model = super::EmbeddingModel::load_default().expect("load model");
        let report =
            super::eval::evaluate_sample(&mut model, &sample_dir, super::eval::DEFAULT_QUERIES)
                .expect("evaluate recall");

        let (recall1, recall3, recall5, recall_all) = (
            report.recall_at(1),
            report.recall_at(3),
            report.recall_at(5),
            report.recall_at(report.chunk_count),
        );
        for row in &report.rows {
            if !matches!(row.rank, Some(r) if r < 5) {
                eprintln!(
                    "recall@5 miss: {:?} -> {:?}, ranked {:?}",
                    row.query, row.expected, row.rank
                );
            }
        }
        eprintln!(
            "sample corpus: {} docs / {} chunks / {} queries; recall@1 = {recall1:.3}, recall@3 = {recall3:.3}, recall@5 = {recall5:.3}",
            report.doc_count,
            report.chunk_count,
            report.rows.len()
        );

        assert!(recall1 >= 0.80, "chunk recall@1 too low: {recall1:.3}");
        assert!(recall3 >= 0.85, "chunk recall@3 too low: {recall3:.3}");
        assert!(recall5 >= 0.85, "chunk recall@5 too low: {recall5:.3}");
        assert_eq!(
            recall_all, 1.0,
            "every relevant chunk should be retrievable"
        );
    }
}
