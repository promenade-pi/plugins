//! Agglomerative hierarchical clustering: the merge tree.
//!
//! Every case starts as its own cluster and the two closest are joined, over
//! and over, until one is left. The record of those joins is the dendrogram,
//! and the reason this is the algorithm to use here — rather than k-means,
//! which pm4py reaches for — is that it is computed **once** and can then be
//! cut at any number of clusters in microseconds. The number of clusters is
//! exactly the parameter nobody knows in advance, so it should be the one that
//! costs nothing to change.
//!
//! The implementation is the nearest-neighbour chain algorithm (Murtagh 1983;
//! Müllner, *Modern hierarchical, agglomerative clustering algorithms*, 2011),
//! which finds the same merges as the obvious "scan for the closest pair"
//! method in O(n²) time instead of O(n³) — and `tests/invariants.rs` checks
//! that claim against the definitions on random inputs, for every linkage.
//!
//! Only the four *reducible* linkages are offered. Nearest-neighbour chains
//! are valid exactly when merging two clusters cannot bring the result closer
//! to a third than either was, which is true of these four and false of
//! centroid and median linkage — so those are not here rather than being here
//! and quietly wrong.

use crate::distance::Condensed;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Linkage {
    /// The two nearest members decide. Finds long straggly clusters, and
    /// chains them together through single outlying cases.
    Single,
    /// The two furthest members decide. Compact clusters, split by outliers.
    Complete,
    /// The average over all member pairs (UPGMA). The usual compromise.
    Average,
    /// Merge the pair that increases the within-cluster spread least. Assumes
    /// the distance is Euclidean; with another metric it is a heuristic, not
    /// Ward's criterion.
    Ward,
}

impl Linkage {
    pub fn id(self) -> &'static str {
        match self {
            Linkage::Single => "single",
            Linkage::Complete => "complete",
            Linkage::Average => "average",
            Linkage::Ward => "ward",
        }
    }

    pub fn parse(id: &str) -> Option<Linkage> {
        Some(match id {
            "single" => Linkage::Single,
            "complete" => Linkage::Complete,
            "average" => Linkage::Average,
            "ward" => Linkage::Ward,
            _ => return None,
        })
    }
}

/// One join, in the order they happen.
///
/// `left` and `right` are node labels: below `n` they are points, at `n + t`
/// they are the cluster the `t`-th merge created. `size` counts cases, not
/// points, because a point may stand for a thousand identical cases.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Merge {
    pub left: u32,
    pub right: u32,
    pub height: f32,
    pub size: u32,
}

/// The Lance–Williams update: the distance from a freshly merged cluster to
/// every other one, from the three distances that already existed.
fn update(method: Linkage, d_ik: f32, d_jk: f32, d_ij: f32, s_i: f64, s_j: f64, s_k: f64) -> f32 {
    match method {
        Linkage::Single => d_ik.min(d_jk),
        Linkage::Complete => d_ik.max(d_jk),
        Linkage::Average => (((s_i * d_ik as f64) + (s_j * d_jk as f64)) / (s_i + s_j)) as f32,
        Linkage::Ward => {
            let total = s_i + s_j + s_k;
            let value = ((s_i + s_k) * (d_ik as f64).powi(2) + (s_j + s_k) * (d_jk as f64).powi(2)
                - s_k * (d_ij as f64).powi(2))
                / total;
            value.max(0.0).sqrt() as f32
        }
    }
}

/// Builds the merge tree.
///
/// `weights` is how many cases each point stands for, and every linkage above
/// uses it: without it a point standing for 4 000 identical cases would pull
/// exactly as hard as one standing for a single case, and the clustering would
/// be of the log's variants rather than of the log.
pub fn build(matrix: &mut Condensed, weights: &[u32], method: Linkage) -> Vec<Merge> {
    let n = matrix.n;
    if n < 2 {
        return Vec::new();
    }
    let mut size: Vec<f64> = weights.iter().map(|&w| w.max(1) as f64).collect();
    // Ward measures the spread a merge adds, not a distance, and its recurrence
    // is only consistent if the matrix it starts from already says that. For
    // two singletons that is `sqrt(2·w_i·w_j / (w_i + w_j)) · d(i, j)` — which
    // is `d(i, j)` exactly when both stand for one case, and is why this is
    // invisible until points carry weights. Without it a point standing for a
    // thousand cases begins as close as one standing for a single case, and
    // the whole tree is built on that.
    if method == Linkage::Ward {
        for i in 0..n {
            for j in (i + 1)..n {
                let scale = (2.0 * size[i] * size[j] / (size[i] + size[j])).sqrt() as f32;
                let scaled = matrix.get(i, j) * scale;
                matrix.set(i, j, scaled);
            }
        }
    }
    let mut active = vec![true; n];
    let mut chain: Vec<usize> = Vec::with_capacity(n);
    // Slot indices, not labels: a slot always stands for whatever cluster now
    // lives in it, which is what lets the labelling pass below be a plain
    // union-find over the same sequence.
    let mut raw: Vec<(usize, usize, f32)> = Vec::with_capacity(n - 1);

    for _ in 0..(n - 1) {
        if chain.is_empty() {
            chain.push((0..n).find(|&i| active[i]).expect("an active cluster"));
        }
        let (a, b, height) = loop {
            let a = *chain.last().expect("a non-empty chain");
            // A tie is resolved towards the chain's previous element. That is
            // not cosmetic: without it two equidistant clusters can point at
            // each other forever and the chain never closes.
            let mut best = usize::MAX;
            let mut best_d = f32::INFINITY;
            if chain.len() >= 2 {
                best = chain[chain.len() - 2];
                best_d = matrix.get(a, best);
            }
            for x in 0..n {
                if active[x] && x != a && matrix.get(a, x) < best_d {
                    best_d = matrix.get(a, x);
                    best = x;
                }
            }
            if chain.len() >= 2 && chain[chain.len() - 2] == best {
                chain.pop();
                chain.pop();
                break (a, best, best_d);
            }
            chain.push(best);
        };

        // Keep the lower slot, so the surviving slot order is deterministic.
        let (keep, gone) = if a < b { (a, b) } else { (b, a) };
        let d_ij = height;
        for k in 0..n {
            if !active[k] || k == keep || k == gone {
                continue;
            }
            let next = update(method, matrix.get(keep, k), matrix.get(gone, k), d_ij, size[keep], size[gone], size[k]);
            matrix.set(keep, k, next);
        }
        size[keep] += size[gone];
        active[gone] = false;
        raw.push((keep, gone, height));
    }

    label(raw, n, weights)
}

/// Turns slot-indexed joins into a dendrogram.
///
/// The chain algorithm does not produce its merges in order of height — it
/// produces them in the order the chains closed — so they are sorted here and
/// then relabelled by union-find. Sorting is sound because every one of these
/// linkages is monotone: a merge is never lower than the merges beneath it.
/// `tests/invariants.rs` asserts that rather than assuming it.
fn label(mut raw: Vec<(usize, usize, f32)>, n: usize, weights: &[u32]) -> Vec<Merge> {
    raw.sort_by(|l, r| l.2.partial_cmp(&r.2).unwrap_or(std::cmp::Ordering::Equal));
    let mut parent: Vec<usize> = (0..(2 * n - 1)).collect();
    let mut cases: Vec<u32> = weights.iter().map(|&w| w.max(1)).collect();
    cases.resize(2 * n - 1, 0);

    fn find(parent: &mut Vec<usize>, mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }

    let mut merges = Vec::with_capacity(raw.len());
    for (t, (i, j, height)) in raw.into_iter().enumerate() {
        let a = find(&mut parent, i);
        let b = find(&mut parent, j);
        let node = n + t;
        parent[a] = node;
        parent[b] = node;
        cases[node] = cases[a] + cases[b];
        merges.push(Merge {
            left: a.min(b) as u32,
            right: a.max(b) as u32,
            height,
            size: cases[node],
        });
    }
    merges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distance::{Condensed, Metric};
    use crate::profiles::Vector;

    fn points(rows: &[&[f32]]) -> Vec<Vector> {
        rows.iter()
            .map(|row| {
                let norm = row.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>().sqrt();
                Vector::new(
                    row.iter()
                        .enumerate()
                        .filter(|&(_, &x)| x != 0.0)
                        .map(|(d, &x)| (d as u32, (x as f64 / norm) as f32))
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn two_tight_groups_merge_within_themselves_first() {
        // Two points on one axis, two on another: the cross distances are the
        // largest, so the last merge must be the one joining the groups.
        let vectors = points(&[&[1.0, 0.0], &[1.0, 0.05], &[0.0, 1.0], &[0.05, 1.0]]);
        let mut matrix = Condensed::build(Metric::Euclidean, &vectors, 2);
        let merges = build(&mut matrix, &[1, 1, 1, 1], Linkage::Average);

        assert_eq!(merges.len(), 3);
        assert_eq!(merges[2].size, 4, "the last merge holds everything");
        assert!(merges[2].height > merges[1].height, "and is the tallest");
        // The first two merges each join two leaves.
        assert!(merges[0].right < 4 && merges[1].right < 4);
    }

    #[test]
    fn ward_starts_from_the_spread_a_merge_would_add_not_from_the_distance() {
        let vectors = points(&[&[1.0, 0.0], &[0.0, 1.0]]);
        let base = {
            let mut matrix = Condensed::build(Metric::Euclidean, &vectors, 2);
            build(&mut matrix, &[1, 1], Linkage::Ward)[0].height
        };
        let weighted = {
            let mut matrix = Condensed::build(Metric::Euclidean, &vectors, 2);
            build(&mut matrix, &[9, 3], Linkage::Ward)[0].height
        };
        // sqrt(2·9·3 / 12) = 2.121…: joining a cluster of nine with one of
        // three costs more than joining two singletons the same distance apart.
        assert!((weighted / base - (2.0f32 * 9.0 * 3.0 / 12.0).sqrt()).abs() < 1e-4);

        // Every other linkage is a distance and must not be rescaled.
        for method in [Linkage::Single, Linkage::Complete, Linkage::Average] {
            let mut matrix = Condensed::build(Metric::Euclidean, &vectors, 2);
            let one = build(&mut matrix, &[1, 1], method)[0].height;
            let mut matrix = Condensed::build(Metric::Euclidean, &vectors, 2);
            let many = build(&mut matrix, &[9, 3], method)[0].height;
            assert!((one - many).abs() < 1e-6, "{}", method.id());
        }
    }

    #[test]
    fn a_point_that_stands_for_many_cases_carries_that_weight() {
        let vectors = points(&[&[1.0, 0.0], &[0.9, 0.1], &[0.0, 1.0]]);
        let mut matrix = Condensed::build(Metric::Euclidean, &vectors, 2);
        let merges = build(&mut matrix, &[500, 1, 2], Linkage::Average);
        assert_eq!(merges[1].size, 503, "sizes count cases, not points");
    }

    #[test]
    fn identical_points_merge_at_no_height_at_all() {
        let vectors = points(&[&[1.0, 1.0], &[1.0, 1.0], &[0.0, 1.0]]);
        let mut matrix = Condensed::build(Metric::Euclidean, &vectors, 2);
        let merges = build(&mut matrix, &[1, 1, 1], Linkage::Complete);
        assert_eq!(merges[0].height, 0.0, "identical profiles are at no distance");
        assert!(merges[1].height > 0.1);
    }

    #[test]
    fn one_point_has_no_merges() {
        let vectors = points(&[&[1.0]]);
        let mut matrix = Condensed::build(Metric::Euclidean, &vectors, 1);
        assert!(build(&mut matrix, &[1], Linkage::Ward).is_empty());
    }
}
