//! The four distances the paper compares, over the sparse profile vectors.
//!
//! Each is a *dissimilarity between two cases' profiles*, and each answers a
//! different question about what "different" means:
//!
//! - **Euclidean** — how far apart the two count vectors are. Sensitive to how
//!   often something happened.
//! - **Cosine** — the angle between them. A case that does the same things in
//!   the same proportions is close, however long it is.
//! - **Jaccard** — the share of the features they do *not* share. Counts stop
//!   mattering; only what occurred at all.
//! - **Hamming** — how many features they disagree on.
//!
//! Every one of them is computed from a single merge of the two sparse
//! vectors, which yields the dot product, the size of the intersection and the
//! size of the union at once. The squared lengths come from the vectors
//! themselves, so nothing here assumes a scaling that `profiles` may or may
//! not have applied.

use crate::profiles::Vector;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Euclidean,
    Cosine,
    Jaccard,
    Hamming,
}

impl Metric {
    pub fn id(self) -> &'static str {
        match self {
            Metric::Euclidean => "euclidean",
            Metric::Cosine => "cosine",
            Metric::Jaccard => "jaccard",
            Metric::Hamming => "hamming",
        }
    }

    pub fn parse(id: &str) -> Option<Metric> {
        Some(match id {
            "euclidean" => Metric::Euclidean,
            "cosine" => Metric::Cosine,
            "jaccard" => Metric::Jaccard,
            "hamming" => Metric::Hamming,
            _ => return None,
        })
    }

    /// Whether this metric reads the profile as presence rather than counts.
    pub fn binary(self) -> bool {
        matches!(self, Metric::Jaccard | Metric::Hamming)
    }
}

/// Everything every metric needs, from one merge of two ascending vectors: the
/// dot product, the summed squared difference, and the sizes of the
/// intersection and the union.
///
/// The squared difference is accumulated directly rather than recovered from
/// `|a|² + |b|² − 2(a·b)`. The identity is exact in arithmetic and not in
/// floats: for two nearly equal profiles it subtracts two nearly equal sums,
/// and what survives under the square root is noise of about 3e-4 — larger
/// than the distances a single-linkage step is choosing between down there.
/// Accumulating the difference costs nothing extra, because the merge has both
/// values in hand at the moment it needs them.
struct Meeting {
    dot: f64,
    diff2: f64,
    both: u32,
    any: u32,
}

fn meet(a: &Vector, b: &Vector) -> Meeting {
    let (a, b) = (&a.entries, &b.entries);
    let (mut i, mut j) = (0usize, 0usize);
    let mut m = Meeting { dot: 0.0, diff2: 0.0, both: 0, any: 0 };
    while i < a.len() && j < b.len() {
        match a[i].0.cmp(&b[j].0) {
            std::cmp::Ordering::Less => {
                m.diff2 += (a[i].1 as f64).powi(2);
                m.any += 1;
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                m.diff2 += (b[j].1 as f64).powi(2);
                m.any += 1;
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                m.dot += a[i].1 as f64 * b[j].1 as f64;
                m.diff2 += (a[i].1 as f64 - b[j].1 as f64).powi(2);
                m.both += 1;
                m.any += 1;
                i += 1;
                j += 1;
            }
        }
    }
    for &(_, value) in &a[i..] {
        m.diff2 += (value as f64).powi(2);
    }
    for &(_, value) in &b[j..] {
        m.diff2 += (value as f64).powi(2);
    }
    m.any += (a.len() - i) as u32 + (b.len() - j) as u32;
    m
}

/// The distance between two profiles: 0 when they are the same, and larger the
/// more they differ. Cosine, Jaccard and Hamming are in `[0, 1]`; Euclidean is
/// bounded by the lengths of the two vectors.
///
/// `dims` is the size of the feature space, which only Hamming needs: it is
/// the share of *all* features the two profiles disagree on, so it depends on
/// how many features exist at all. That makes its absolute value small on a
/// wide profile — it is a ranking, not a percentage of anything a reader would
/// recognise — but it orders pairs exactly as the count of disagreements does,
/// which is what every use of it here needs.
pub fn distance(metric: Metric, a: &Vector, b: &Vector, dims: usize) -> f32 {
    let Meeting { dot, diff2, both, any } = meet(a, b);
    let (na, nb) = (a.norm2 as f64, b.norm2 as f64);
    let value = match metric {
        Metric::Euclidean => diff2.max(0.0).sqrt(),
        Metric::Cosine => {
            let scale = (na * nb).sqrt();
            if scale <= 0.0 {
                if na == nb { 0.0 } else { 1.0 }
            } else {
                (1.0 - dot / scale).clamp(0.0, 1.0)
            }
        }
        Metric::Jaccard => {
            if any == 0 {
                0.0
            } else {
                1.0 - both as f64 / any as f64
            }
        }
        Metric::Hamming => {
            if dims == 0 {
                0.0
            } else {
                (any - both) as f64 / dims as f64
            }
        }
    };
    value as f32
}

/// The condensed upper triangle of the distance matrix, row-major:
/// `index(i, j)` for `i < j`.
///
/// Held as `f32`: at the 6000-point cap the full matrix is 18 million
/// distances, which is 72 MB here and 144 MB as `f64`, and no linkage
/// decision in this crate is made on a difference a `f32` cannot see.
#[derive(Clone)]
pub struct Condensed {
    pub n: usize,
    pub values: Vec<f32>,
}

#[inline]
pub fn index(n: usize, i: usize, j: usize) -> usize {
    debug_assert!(i < j && j < n);
    n * i - i * (i + 1) / 2 + (j - i - 1)
}

impl Condensed {
    pub fn build(metric: Metric, vectors: &[Vector], dims: usize) -> Condensed {
        let n = vectors.len();
        let mut values = vec![0.0f32; n * n.saturating_sub(1) / 2];
        for i in 0..n {
            for j in (i + 1)..n {
                values[index(n, i, j)] = distance(metric, &vectors[i], &vectors[j], dims);
            }
        }
        Condensed { n, values }
    }

    #[inline]
    pub fn get(&self, i: usize, j: usize) -> f32 {
        if i == j {
            0.0
        } else if i < j {
            self.values[index(self.n, i, j)]
        } else {
            self.values[index(self.n, j, i)]
        }
    }

    #[inline]
    pub fn set(&mut self, i: usize, j: usize, value: f32) {
        if i == j {
            return;
        }
        let at = if i < j { index(self.n, i, j) } else { index(self.n, j, i) };
        self.values[at] = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(entries: &[(u32, f32)]) -> Vector {
        Vector::new(entries.to_vec())
    }

    fn unit(entries: &[(u32, f32)]) -> Vector {
        let norm = entries.iter().map(|&(_, x)| (x as f64) * (x as f64)).sum::<f64>().sqrt();
        Vector::new(entries.iter().map(|&(d, x)| (d, (x as f64 / norm) as f32)).collect())
    }

    const ALL: [Metric; 4] = [Metric::Euclidean, Metric::Cosine, Metric::Jaccard, Metric::Hamming];

    #[test]
    fn a_profile_is_at_no_distance_from_itself() {
        let a = unit(&[(0, 2.0), (3, 1.0), (7, 5.0)]);
        for metric in ALL {
            assert_eq!(distance(metric, &a, &a, 10), 0.0, "{}", metric.id());
        }
    }

    #[test]
    fn distance_does_not_depend_on_which_profile_comes_first() {
        let a = unit(&[(0, 1.0), (2, 3.0)]);
        let b = unit(&[(1, 2.0), (2, 1.0)]);
        for metric in ALL {
            assert_eq!(distance(metric, &a, &b, 5), distance(metric, &b, &a, 5), "{}", metric.id());
        }
    }

    #[test]
    fn profiles_with_nothing_in_common_are_as_far_apart_as_the_metric_allows() {
        let a = unit(&[(0, 1.0)]);
        let b = unit(&[(1, 1.0)]);
        assert!((distance(Metric::Euclidean, &a, &b, 2) - 2.0f32.sqrt()).abs() < 1e-6);
        assert_eq!(distance(Metric::Cosine, &a, &b, 2), 1.0);
        assert_eq!(distance(Metric::Jaccard, &a, &b, 2), 1.0);
        assert_eq!(distance(Metric::Hamming, &a, &b, 2), 1.0);
    }

    #[test]
    fn cosine_sees_proportions_and_euclidean_sees_magnitude() {
        // The same proportions at five times the length.
        let short = v(&[(0, 1.0), (1, 2.0)]);
        let long = v(&[(0, 5.0), (1, 10.0)]);
        assert!(distance(Metric::Cosine, &short, &long, 2) < 1e-6, "same direction");
        assert!(distance(Metric::Euclidean, &short, &long, 2) > 8.0, "different place");

        // Scaled to unit length first — which is what `profiles` does to every
        // count block — they are the same point for both.
        assert!(distance(Metric::Euclidean, &unit(&[(0, 1.0), (1, 2.0)]), &unit(&[(0, 5.0), (1, 10.0)]), 2) < 1e-3);
    }

    #[test]
    fn jaccard_counts_features_and_hamming_counts_disagreements() {
        let a = v(&[(0, 1.0), (1, 1.0), (2, 1.0)]);
        let b = v(&[(1, 1.0), (2, 1.0), (3, 1.0)]);
        // 2 shared of 4 seen.
        assert!((distance(Metric::Jaccard, &a, &b, 10) - 0.5).abs() < 1e-6);
        // 2 disagreements of 10 dimensions.
        assert!((distance(Metric::Hamming, &a, &b, 10) - 0.2).abs() < 1e-6);
    }

    #[test]
    fn the_condensed_matrix_is_the_pairwise_distances() {
        let vectors = vec![unit(&[(0, 1.0)]), unit(&[(0, 1.0), (1, 1.0)]), unit(&[(1, 1.0)])];
        let matrix = Condensed::build(Metric::Cosine, &vectors, 2);
        for i in 0..3 {
            assert_eq!(matrix.get(i, i), 0.0);
            for j in 0..3 {
                assert_eq!(matrix.get(i, j), matrix.get(j, i));
                if i != j {
                    assert_eq!(matrix.get(i, j), distance(Metric::Cosine, &vectors[i], &vectors[j], 2));
                }
            }
        }
    }
}
