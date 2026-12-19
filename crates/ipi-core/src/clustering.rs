//! Deterministic, fixed-point clustering primitives for the text track.
//!
//! The main entry point is [`FixedPointKMeans`], which seeds deterministically
//! with [`farthest_first_centroids`] and then runs integer-only Lloyd
//! iterations. [`SingleCell`] is the degenerate k=1 default used by the simple
//! build path.
//!
//! Vectors are quantized embeddings: CL2-normalized, scaled by [`SCALE`] (1e6),
//! and stored as `i32`. Cosine similarity is `dot / SCALE^2`, so a distance in
//! the same units is [`UNIT_SQ`] minus the dot product.
//!
//! # Determinism rules
//!
//! All arithmetic is integer-only. Every routine processes vectors in their
//! given order and resolves ties to the lowest index, so the same inputs always
//! produce the same cells. Never introduce floating point or map iteration
//! order into this pipeline.

use serde::{Deserialize, Serialize};

/// A quantized embedding: CL2-normalized, scaled by [`SCALE`].
pub type Vector = Vec<i32>;

/// Fixed-point scale for unit-length vectors.
pub const SCALE: i64 = 1_000_000;

/// Dot product of two identical unit vectors (`SCALE^2`).
pub const UNIT_SQ: i64 = SCALE * SCALE;

/// A cell centroid and its member count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Centroid {
    pub vector: Vector,
    pub count: u64,
}

impl Centroid {
    pub fn new(vector: Vector, count: u64) -> Self {
        Self { vector, count }
    }
}

/// Running statistics for a cell, including its radius (max cosine distance).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellStats {
    pub count: u64,
    pub mean_distance: i64,
    pub m2_distance: i128,
    pub radius: i64,
}

impl CellStats {
    /// Welford update with a fixed-point cosine distance.
    pub fn update(&mut self, distance: i64) {
        self.count += 1;
        let count = self.count as i128;
        let d = distance as i128;
        let delta = d - self.mean_distance as i128;
        self.mean_distance = (self.mean_distance as i128 + delta / count) as i64;
        let delta2 = d - self.mean_distance as i128;
        self.m2_distance += delta * delta2;
        self.radius = self.radius.max(distance);
    }

    /// Population variance in squared distance units.
    pub fn variance(&self) -> i128 {
        if self.count == 0 {
            0
        } else {
            self.m2_distance / self.count as i128
        }
    }
}

/// Clustering metadata for one cell: centroid, running stats, and freeze flag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellMeta {
    pub centroid: Centroid,
    pub stats: CellStats,
    pub frozen: bool,
}

/// Knobs for the k-means implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KMeansParams {
    pub max_iters: usize,
    pub tolerance: i64,
}

impl Default for KMeansParams {
    fn default() -> Self {
        Self {
            max_iters: 25,
            tolerance: 0,
        }
    }
}

/// The clustering contract: build `k` cells, and split a shard (k=2).
pub trait Clusterer {
    /// Build up to `k` cells from `vectors`.
    fn build(&self, vectors: &[Vector], k: usize) -> Vec<CellMeta>;

    /// Split a shard's members into two cells (deterministic).
    fn split(&self, vectors: &[Vector]) -> Vec<CellMeta>;
}

/// Degenerate k=1 clusterer (one cell).
#[derive(Debug, Clone, Copy, Default)]
pub struct SingleCell;

/// Deterministic fixed-point k-means.
#[derive(Debug, Clone, Copy, Default)]
pub struct FixedPointKMeans {
    pub params: KMeansParams,
}

impl FixedPointKMeans {
    pub fn new(params: KMeansParams) -> Self {
        Self { params }
    }
}

/// Dot product of two vectors (same dimension).
pub fn dot(a: &[i32], b: &[i32]) -> i64 {
    a.iter().zip(b).map(|(&x, &y)| x as i64 * y as i64).sum()
}

/// Cosine distance for unit vectors: [`UNIT_SQ`] minus the dot product.
pub fn cosine_distance(a: &[i32], b: &[i32]) -> i64 {
    UNIT_SQ - dot(a, b)
}

fn div_round(total: i64, n: i64) -> i64 {
    debug_assert!(n > 0);
    if total >= 0 {
        (total + n / 2) / n
    } else {
        -((-total + n / 2) / n)
    }
}

fn clamp_i32(x: i64) -> i32 {
    x.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// Component-wise mean of `vectors` (empty input gives an empty vector).
pub fn mean_vector(vectors: &[Vector]) -> Vector {
    let Some(first) = vectors.first() else {
        return Vec::new();
    };
    let dim = first.len();
    let mut sums = vec![0i64; dim];
    let mut count = 0i64;
    for vector in vectors {
        if vector.len() != dim {
            continue;
        }
        for (sum, &x) in sums.iter_mut().zip(vector) {
            *sum += x as i64;
        }
        count += 1;
    }
    if count == 0 {
        return Vec::new();
    }
    sums.iter()
        .map(|&sum| clamp_i32(div_round(sum, count)))
        .collect()
}

/// Integer square root (deterministic; no floating point).
pub fn isqrt_i64(n: i64) -> i64 {
    if n <= 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// Renormalize a vector to CL2 unit length in fixed point.
pub fn normalize_to_unit(vector: &mut [i32]) {
    let norm_sq: i64 = vector.iter().map(|&x| x as i64 * x as i64).sum();
    if norm_sq == 0 {
        return;
    }
    let norm = isqrt_i64(norm_sq);
    if norm == 0 {
        return;
    }
    for x in vector.iter_mut() {
        *x = clamp_i32((*x as i64) * SCALE / norm);
    }
}

/// Nearest centroid by dot product; ties pick the lowest index.
pub fn nearest_centroid(centroids: &[Centroid], vector: &[i32]) -> Option<usize> {
    let mut best = None;
    let mut best_dot = i64::MIN;
    for (index, centroid) in centroids.iter().enumerate() {
        let score = dot(&centroid.vector, vector);
        if score > best_dot {
            best_dot = score;
            best = Some(index);
        }
    }
    best
}

/// Assign every vector to its nearest centroid (deterministic ties).
pub fn assignments(centroids: &[Centroid], vectors: &[Vector]) -> Vec<Option<usize>> {
    vectors
        .iter()
        .map(|vector| nearest_centroid(centroids, vector))
        .collect()
}

/// Recompute component-wise means for each cluster; `None` for empty clusters.
pub fn cluster_means(
    vectors: &[Vector],
    assignments: &[Option<usize>],
    k: usize,
) -> Vec<Option<Vector>> {
    let mut sums: Vec<Vec<i64>> = vec![Vec::new(); k];
    let mut counts = vec![0u64; k];
    for (vector, assignment) in vectors.iter().zip(assignments) {
        let Some(target) = *assignment else {
            continue;
        };
        if target >= k {
            continue;
        }
        if sums[target].is_empty() {
            sums[target] = vec![0; vector.len()];
        }
        if sums[target].len() != vector.len() {
            continue;
        }
        for (sum, &x) in sums[target].iter_mut().zip(vector) {
            *sum += x as i64;
        }
        counts[target] += 1;
    }

    let mut means = vec![None; k];
    for ((slot, sum), &count) in means.iter_mut().zip(sums).zip(&counts) {
        if count == 0 {
            continue;
        }
        *slot = Some(
            sum.iter()
                .map(|&value| clamp_i32(div_round(value, count as i64)))
                .collect(),
        );
    }
    means
}

/// Deterministic coverage-oriented seeding (farthest-first traversal).
pub fn farthest_first_centroids(vectors: &[Vector], k: usize) -> Vec<Centroid> {
    if vectors.is_empty() || k == 0 {
        return Vec::new();
    }
    let k = k.min(vectors.len());
    let mean = mean_vector(vectors);

    // Start at the point closest to the global mean (lowest index on ties).
    let mut first = 0usize;
    let mut first_distance = i64::MAX;
    for (index, vector) in vectors.iter().enumerate() {
        let distance = cosine_distance(&mean, vector).abs();
        if distance < first_distance {
            first_distance = distance;
            first = index;
        }
    }

    let mut chosen = vec![first];
    while chosen.len() < k {
        let mut next = None;
        let mut next_distance = i64::MIN;
        for (index, vector) in vectors.iter().enumerate() {
            if chosen.contains(&index) {
                continue;
            }
            let mut nearest = i64::MAX;
            for &center in &chosen {
                let distance = cosine_distance(&vectors[center], vector);
                if distance < nearest {
                    nearest = distance;
                }
            }
            if nearest > next_distance {
                next_distance = nearest;
                next = Some(index);
            }
        }
        match next {
            Some(index) => chosen.push(index),
            None => break,
        }
    }

    chosen
        .into_iter()
        .map(|index| Centroid::new(vectors[index].clone(), 0))
        .collect()
}

/// Build cell metadata (centroid + stats) by assigning `vectors` to `centroids`.
pub fn build_cells_from_centroids(centroids: &[Centroid], vectors: &[Vector]) -> Vec<CellMeta> {
    let mut cells: Vec<CellMeta> = centroids
        .iter()
        .map(|centroid| {
            let mut centroid = centroid.clone();
            centroid.count = 0;
            CellMeta {
                centroid,
                stats: CellStats::default(),
                frozen: false,
            }
        })
        .collect();

    for (vector, assignment) in vectors.iter().zip(assignments(centroids, vectors)) {
        let Some(index) = assignment else {
            continue;
        };
        let distance = cosine_distance(&centroids[index].vector, vector);
        cells[index].stats.update(distance);
        cells[index].centroid.count += 1;
    }
    cells
}

impl Clusterer for SingleCell {
    fn build(&self, vectors: &[Vector], _k: usize) -> Vec<CellMeta> {
        if vectors.is_empty() {
            return Vec::new();
        }
        let centroid = Centroid::new(mean_vector(vectors), vectors.len() as u64);
        build_cells_from_centroids(&[centroid], vectors)
    }

    fn split(&self, vectors: &[Vector]) -> Vec<CellMeta> {
        let mid = vectors.len() / 2;
        let (left, right) = vectors.split_at(mid);
        let centroids = [
            Centroid::new(mean_vector(left), left.len() as u64),
            Centroid::new(mean_vector(right), right.len() as u64),
        ];
        build_cells_from_centroids(&centroids, vectors)
    }
}

impl FixedPointKMeans {
    /// Deterministic fixed-point k-means.
    ///
    /// Seeds with [`farthest_first_centroids`], then runs Lloyd iterations:
    /// assign to the nearest centroid, recompute component-wise means, and stop
    /// when the total centroid shift is within `tolerance` or `max_iters` is
    /// reached. Empty clusters keep their previous centroid (deterministic).
    pub fn fit(&self, vectors: &[Vector], k: usize) -> Vec<Centroid> {
        if vectors.is_empty() || k == 0 {
            return Vec::new();
        }
        let k = k.min(vectors.len());
        let mut centroids = farthest_first_centroids(vectors, k);
        if centroids.is_empty() {
            return centroids;
        }

        for _ in 0..self.params.max_iters {
            let assigned = assignments(&centroids, vectors);
            let means = cluster_means(vectors, &assigned, k);
            let mut shift: i64 = 0;

            for (index, mean) in means.into_iter().enumerate() {
                let Some(vector) = mean else {
                    continue; // empty cluster: keep the previous centroid
                };
                let previous = &centroids[index].vector;
                if vector.len() != previous.len() {
                    continue;
                }
                shift += vector
                    .iter()
                    .zip(previous)
                    .map(|(&new, &old)| (new as i64 - old as i64).abs())
                    .sum::<i64>();
                centroids[index] = Centroid::new(vector, 0);
            }

            if shift <= self.params.tolerance {
                break;
            }
        }

        // Final member counts for the returned centroids.
        let assigned = assignments(&centroids, vectors);
        let mut counts = vec![0u64; centroids.len()];
        for target in assigned.iter().flatten() {
            if *target < counts.len() {
                counts[*target] += 1;
            }
        }
        for (centroid, &count) in centroids.iter_mut().zip(&counts) {
            centroid.count = count;
        }

        centroids
    }
}

impl Clusterer for FixedPointKMeans {
    fn build(&self, vectors: &[Vector], k: usize) -> Vec<CellMeta> {
        build_cells_from_centroids(&self.fit(vectors, k), vectors)
    }

    fn split(&self, vectors: &[Vector]) -> Vec<CellMeta> {
        self.build(vectors, 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: i32, y: i32, z: i32) -> Vector {
        vec![x, y, z]
    }

    fn unit(x: i32, y: i32, z: i32) -> Vector {
        v(x * SCALE as i32, y * SCALE as i32, z * SCALE as i32)
    }

    #[test]
    fn dot_and_cosine_distance() {
        let a = unit(1, 0, 0);
        assert_eq!(dot(&a, &a), UNIT_SQ);
        assert_eq!(cosine_distance(&a, &a), 0);
        assert_eq!(cosine_distance(&a, &unit(-1, 0, 0)), 2 * UNIT_SQ);
    }

    #[test]
    fn nearest_centroid_breaks_ties_by_index() {
        let centroids = vec![
            Centroid::new(unit(1, 0, 0), 0),
            Centroid::new(unit(1, 0, 0), 0),
        ];
        assert_eq!(nearest_centroid(&centroids, &unit(1, 0, 0)), Some(0));
    }

    #[test]
    fn single_cell_covers_every_vector() {
        let vectors = vec![unit(1, 0, 0), unit(0, 1, 0), unit(0, 0, 1)];
        let cells = SingleCell.build(&vectors, 1);
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].stats.count, 3);
        assert_eq!(cells[0].centroid.count, 3);
    }

    #[test]
    fn welford_tracks_mean_and_radius() {
        let mut stats = CellStats::default();
        stats.update(0);
        stats.update(10);
        stats.update(20);
        assert_eq!(stats.count, 3);
        assert_eq!(stats.mean_distance, 10);
        assert_eq!(stats.radius, 20);
        assert_eq!(stats.variance(), 66);
    }

    #[test]
    fn cluster_means_rounds_to_nearest() {
        let vectors = vec![v(2, 0, 0), v(4, 0, 0)];
        let assigned = [Some(0usize), Some(0usize)];
        let means = cluster_means(&vectors, &assigned, 1);
        assert_eq!(means[0], Some(v(3, 0, 0)));
    }

    #[test]
    fn farthest_first_is_deterministic_and_distinct() {
        let vectors = vec![unit(1, 0, 0), unit(0, 1, 0), unit(0, 0, 1), unit(-1, 0, 0)];
        let first = farthest_first_centroids(&vectors, 3);
        let second = farthest_first_centroids(&vectors, 3);
        assert_eq!(first, second);
        assert_eq!(first.len(), 3);
        let mut seen = std::collections::HashSet::new();
        for centroid in &first {
            assert!(seen.insert(centroid.vector.clone()));
        }
    }

    #[test]
    fn normalize_to_unit_is_deterministic() {
        let mut a = vec![3 * SCALE as i32, 4 * SCALE as i32, 0];
        let mut b = a.clone();
        normalize_to_unit(&mut a);
        normalize_to_unit(&mut b);
        assert_eq!(a, b);
        let norm_sq: i64 = a.iter().map(|&x| x as i64 * x as i64).sum();
        assert!((norm_sq - UNIT_SQ).abs() < SCALE * 10);
    }

    #[test]
    fn kmeans_separates_two_blobs() {
        let mut vectors = Vec::new();
        for _ in 0..5 {
            vectors.push(unit(1, 0, 0));
        }
        for _ in 0..5 {
            vectors.push(unit(-1, 0, 0));
        }
        let cells = FixedPointKMeans::default().build(&vectors, 2);
        let again = FixedPointKMeans::default().build(&vectors, 2);
        assert_eq!(cells, again, "k-means must be deterministic");
        assert_eq!(cells.len(), 2);
        assert!(cells.iter().all(|cell| cell.stats.count == 5));
    }
}
