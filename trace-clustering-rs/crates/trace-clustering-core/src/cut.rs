//! Cutting the tree, and judging where to cut it.

use crate::distance::Condensed;
use crate::linkage::Merge;

/// Assigns every point to one of `k` clusters by applying the first `n - k`
/// merges and stopping.
///
/// Labels come out `0..k`, ordered by the number of *cases* each cluster holds,
/// so cluster 0 is always the biggest — a cut at 5 and a cut at 6 therefore
/// still talk about roughly the same "cluster 1", which is what makes dragging
/// the slider readable instead of a reshuffle.
pub fn cut(merges: &[Merge], n: usize, weights: &[u32], k: usize) -> Vec<u32> {
    cut_detail(merges, n, weights, k).0
}

/// The cut, plus the dendrogram node each cluster is rooted at — which is what
/// lets a coarser cut be derived from a finer one instead of recomputed.
pub fn cut_detail(merges: &[Merge], n: usize, weights: &[u32], k: usize) -> (Vec<u32>, Vec<usize>) {
    let k = k.clamp(1, n.max(1));
    let mut parent: Vec<usize> = (0..(2 * n).max(1) - 1).collect();
    let applied = n.saturating_sub(k);
    for (t, merge) in merges.iter().enumerate().take(applied) {
        let node = n + t;
        parent[merge.left as usize] = node;
        parent[merge.right as usize] = node;
    }

    fn root(parent: &[usize], mut x: usize) -> usize {
        while parent[x] != x {
            x = parent[x];
        }
        x
    }

    let roots: Vec<usize> = (0..n).map(|i| root(&parent, i)).collect();
    let mut cases: std::collections::HashMap<usize, u32> = std::collections::HashMap::new();
    for i in 0..n {
        *cases.entry(roots[i]).or_insert(0) += weights[i].max(1);
    }
    let mut order: Vec<(usize, u32)> = cases.into_iter().collect();
    // Biggest first; the root node breaks ties so the order never depends on
    // hashing or on iteration order.
    order.sort_by(|l, r| r.1.cmp(&l.1).then(l.0.cmp(&r.0)));
    let rank: std::collections::HashMap<usize, u32> =
        order.iter().enumerate().map(|(i, &(r, _))| (r, i as u32)).collect();

    (
        roots.iter().map(|r| rank[r]).collect(),
        order.into_iter().map(|(r, _)| r).collect(),
    )
}

/// How well each point sits in the cluster it was given.
///
/// > Rousseeuw, P.J. (1987). *Silhouettes: a graphical aid to the
/// > interpretation and validation of cluster analysis.* J. Comput. Appl.
/// > Math. 20, 53–65.
///
/// For a point: `a` is its mean distance to the rest of its own cluster, `b`
/// the mean distance to the nearest *other* cluster, and the silhouette is
/// `(b − a) / max(a, b)` — 1 when it is far closer to its own than to any
/// other, 0 when it sits on the border, negative when it would be happier
/// elsewhere. The mean over the log is the one number that says whether a cut
/// found structure or only cut something.
///
/// Weighted throughout, for the same reason the linkage is: the mean is over
/// cases, not over distinct profiles. A cluster of one point is scored 0 — it
/// has no within-cluster distance, and calling that a perfect fit would make
/// "one cluster per outlier" the best answer every time.
pub struct Silhouette {
    pub overall: f64,
    pub per_cluster: Vec<f64>,
    pub per_point: Vec<f64>,
}

pub fn silhouette(matrix: &Condensed, weights: &[u32], labels: &[u32], k: usize) -> Silhouette {
    let n = matrix.n;
    let mut per_point = vec![0.0f64; n];
    let mut cluster_cases = vec![0.0f64; k];
    for i in 0..n {
        cluster_cases[labels[i] as usize] += weights[i].max(1) as f64;
    }

    for i in 0..n {
        let own = labels[i] as usize;
        let mut sums = vec![0.0f64; k];
        for j in 0..n {
            if i == j {
                continue;
            }
            sums[labels[j] as usize] += matrix.get(i, j) as f64 * weights[j].max(1) as f64;
        }
        // The point's own weight counts towards its cluster's population but
        // not towards its own distance: a point stands for identical cases, so
        // the distances among them are zero and there are w(w-1) of them.
        let own_peers = cluster_cases[own] - 1.0;
        let a = if own_peers > 0.0 { sums[own] / own_peers } else { 0.0 };
        let b = (0..k)
            .filter(|&c| c != own && cluster_cases[c] > 0.0)
            .map(|c| sums[c] / cluster_cases[c])
            .fold(f64::INFINITY, f64::min);
        per_point[i] = if !b.is_finite() || own_peers <= 0.0 {
            0.0
        } else {
            let scale = a.max(b);
            if scale > 0.0 { (b - a) / scale } else { 0.0 }
        };
    }

    let mut per_cluster = vec![0.0f64; k];
    for i in 0..n {
        per_cluster[labels[i] as usize] += per_point[i] * weights[i].max(1) as f64;
    }
    for c in 0..k {
        if cluster_cases[c] > 0.0 {
            per_cluster[c] /= cluster_cases[c];
        }
    }
    let total: f64 = cluster_cases.iter().sum();
    let overall = if total > 0.0 {
        (0..k).map(|c| per_cluster[c] * cluster_cases[c]).sum::<f64>() / total
    } else {
        0.0
    };
    Silhouette { overall, per_cluster, per_point }
}

/// Every cut from `kmax` clusters down to one, scored, in a single pass over
/// the distance matrix.
///
/// Scoring one cut costs O(n²); scoring twenty of them naively costs twenty
/// times that, and on a real log that is the difference between a tool that
/// answers "how many clusters?" and one that makes you guess. It is avoidable
/// because the cuts are *nested*: going from k+1 clusters to k merges two of
/// them and leaves the rest alone, so each point's distance to the merged
/// cluster is the sum of its distances to the two halves. One O(n²) pass fills
/// that table at the finest cut, and every coarser cut is column arithmetic.
///
/// `tests/invariants.rs` checks every level against `silhouette` computed from
/// scratch, which is the only reason this shortcut is allowed to exist.
pub struct Ladder {
    /// Index `k - 1`.
    pub scores: Vec<f64>,
    pub labels: Vec<Vec<u32>>,
    pub per_point: Vec<Vec<f64>>,
}

impl Ladder {
    pub fn best_k(&self, lowest: usize) -> usize {
        let mut best = lowest.max(2).min(self.scores.len().max(1));
        let mut best_score = f64::NEG_INFINITY;
        for k in lowest.max(2)..=self.scores.len() {
            if self.scores[k - 1] > best_score {
                best_score = self.scores[k - 1];
                best = k;
            }
        }
        best
    }
}

pub fn ladder(matrix: &Condensed, weights: &[u32], merges: &[Merge], kmax: usize) -> Ladder {
    let n = matrix.n;
    let kmax = kmax.clamp(1, n.max(1));
    let mut scores = vec![0.0f64; kmax];
    let mut labels = vec![Vec::new(); kmax];
    let mut per_point = vec![Vec::new(); kmax];

    // The finest cut, and the node each of its clusters is rooted at.
    let (mut current, roots) = cut_detail(merges, n, weights, kmax);
    let live = roots.len();
    // node id -> column, so a later merge can find the two columns it joins.
    let mut column: std::collections::HashMap<usize, usize> =
        roots.iter().enumerate().map(|(c, &node)| (node, c)).collect();

    // The one O(n²) pass.
    let mut sums = vec![0.0f64; n * live];
    for i in 0..n {
        for j in 0..n {
            if i == j {
                continue;
            }
            sums[i * live + current[j] as usize] += matrix.get(i, j) as f64 * weights[j].max(1) as f64;
        }
    }
    let mut cases = vec![0.0f64; live];
    for i in 0..n {
        cases[current[i] as usize] += weights[i].max(1) as f64;
    }
    let mut alive: Vec<bool> = vec![true; live];
    let mut root_of: Vec<usize> = roots.clone();

    let mut k = live;
    let mut merge_at = n.saturating_sub(live);
    loop {
        let (score, points) = score_from_sums(&sums, &cases, &alive, &current, weights, live, n);
        let (ordered, _) = rank(&current, &cases, &alive, &root_of, live);
        scores[k - 1] = score;
        per_point[k - 1] = points;
        labels[k - 1] = ordered;
        if k == 1 {
            break;
        }
        // Apply the next merge: two columns become one.
        let merge = match merges.get(merge_at) {
            Some(m) => *m,
            None => break,
        };
        merge_at += 1;
        let (Some(&a), Some(&b)) = (column.get(&(merge.left as usize)), column.get(&(merge.right as usize)))
        else {
            break;
        };
        for i in 0..n {
            sums[i * live + a] += sums[i * live + b];
        }
        cases[a] += cases[b];
        alive[b] = false;
        for c in current.iter_mut() {
            if *c as usize == b {
                *c = a as u32;
            }
        }
        root_of[a] = n + merge_at - 1;
        column.insert(n + merge_at - 1, a);
        k -= 1;
    }
    Ladder { scores, labels, per_point }
}

/// Silhouettes for the current columns, straight out of the sums table.
fn score_from_sums(
    sums: &[f64], cases: &[f64], alive: &[bool], current: &[u32], weights: &[u32], live: usize, n: usize,
) -> (f64, Vec<f64>) {
    let mut points = vec![0.0f64; n];
    for i in 0..n {
        let own = current[i] as usize;
        let peers = cases[own] - 1.0;
        let a = if peers > 0.0 { sums[i * live + own] / peers } else { 0.0 };
        let b = (0..live)
            .filter(|&c| alive[c] && c != own && cases[c] > 0.0)
            .map(|c| sums[i * live + c] / cases[c])
            .fold(f64::INFINITY, f64::min);
        points[i] = if !b.is_finite() || peers <= 0.0 {
            0.0
        } else {
            let scale = a.max(b);
            if scale > 0.0 { (b - a) / scale } else { 0.0 }
        };
    }
    let total: f64 = (0..n).map(|i| weights[i].max(1) as f64).sum();
    let overall = if total > 0.0 {
        (0..n).map(|i| points[i] * weights[i].max(1) as f64).sum::<f64>() / total
    } else {
        0.0
    };
    (overall, points)
}

/// Renumbers the live columns biggest-cluster-first, as `cut` does.
fn rank(
    current: &[u32], cases: &[f64], alive: &[bool], root_of: &[usize], live: usize,
) -> (Vec<u32>, Vec<usize>) {
    let mut order: Vec<usize> = (0..live).filter(|&c| alive[c]).collect();
    order.sort_by(|&l, &r| {
        cases[r].partial_cmp(&cases[l]).unwrap_or(std::cmp::Ordering::Equal).then(root_of[l].cmp(&root_of[r]))
    });
    let mut rank = vec![0u32; live];
    for (i, &c) in order.iter().enumerate() {
        rank[c] = i as u32;
    }
    (current.iter().map(|&c| rank[c as usize]).collect(), order)
}

/// The point of a cluster whose total distance to the rest of the cluster is
/// smallest — the case a reader should be shown as "this is what this cluster
/// looks like". A mean of profiles is not a trace and cannot be shown.
pub fn medoid(matrix: &Condensed, weights: &[u32], labels: &[u32], cluster: u32) -> Option<usize> {
    let members: Vec<usize> = (0..matrix.n).filter(|&i| labels[i] == cluster).collect();
    members
        .iter()
        .map(|&i| {
            let cost: f64 = members
                .iter()
                .map(|&j| matrix.get(i, j) as f64 * weights[j].max(1) as f64)
                .sum();
            (i, cost)
        })
        .min_by(|l, r| l.1.partial_cmp(&r.1).unwrap_or(std::cmp::Ordering::Equal).then(l.0.cmp(&r.0)))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distance::{Condensed, Metric};
    use crate::linkage::{build, Linkage};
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

    fn two_groups() -> (Condensed, Vec<Merge>) {
        let vectors = points(&[&[1.0, 0.0], &[1.0, 0.05], &[0.0, 1.0], &[0.05, 1.0]]);
        let mut matrix = Condensed::build(Metric::Euclidean, &vectors, 2);
        let merges = build(&mut matrix, &[1, 1, 1, 1], Linkage::Average);
        (Condensed::build(Metric::Euclidean, &vectors, 2), merges)
    }

    #[test]
    fn a_cut_at_two_finds_the_two_groups() {
        let (matrix, merges) = two_groups();
        let labels = cut(&merges, matrix.n, &[1, 1, 1, 1], 2);
        assert_eq!(labels[0], labels[1]);
        assert_eq!(labels[2], labels[3]);
        assert_ne!(labels[0], labels[2]);
    }

    #[test]
    fn a_cut_at_one_is_the_whole_log_and_at_n_is_every_point_alone() {
        let (matrix, merges) = two_groups();
        assert_eq!(cut(&merges, matrix.n, &[1; 4], 1), vec![0, 0, 0, 0]);
        let all = cut(&merges, matrix.n, &[1; 4], 4);
        let mut distinct = all.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 4);
    }

    #[test]
    fn the_biggest_cluster_is_cluster_zero() {
        let vectors = points(&[&[1.0, 0.0], &[1.0, 0.02], &[0.0, 1.0]]);
        let mut matrix = Condensed::build(Metric::Euclidean, &vectors, 2);
        let merges = build(&mut matrix, &[1, 1, 900], Linkage::Average);
        let labels = cut(&merges, 3, &[1, 1, 900], 2);
        assert_eq!(labels[2], 0, "900 cases outweigh two");
    }

    #[test]
    fn the_silhouette_is_high_when_the_groups_are_real() {
        let (matrix, merges) = two_groups();
        let labels = cut(&merges, matrix.n, &[1; 4], 2);
        let s = silhouette(&matrix, &[1; 4], &labels, 2);
        assert!(s.overall > 0.9, "clean split, got {}", s.overall);

        // The same points cut somewhere they should not be.
        let bad = vec![0u32, 1, 0, 1];
        assert!(silhouette(&matrix, &[1; 4], &bad, 2).overall < 0.0);
    }

    #[test]
    fn a_cluster_of_one_point_scores_zero_rather_than_perfect() {
        let vectors = points(&[&[1.0, 0.0], &[1.0, 0.05], &[0.0, 1.0]]);
        let matrix = Condensed::build(Metric::Euclidean, &vectors, 2);
        let s = silhouette(&matrix, &[1, 1, 1], &[0, 0, 1], 2);
        assert_eq!(s.per_point[2], 0.0);
    }

    #[test]
    fn the_medoid_is_the_most_central_member() {
        let vectors = points(&[&[1.0, 0.0], &[1.0, 0.1], &[1.0, 0.2]]);
        let matrix = Condensed::build(Metric::Euclidean, &vectors, 2);
        assert_eq!(medoid(&matrix, &[1, 1, 1], &[0, 0, 0], 0), Some(1));
    }
}
