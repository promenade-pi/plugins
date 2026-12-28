//! The executable invariants.
//!
//! Clustering has no ground truth, which is exactly why it needs these: a
//! clustering that is subtly wrong looks precisely like a clustering that is
//! right, and no screenshot of a dendrogram will ever say otherwise.
//!
//! 1. **The fast algorithm finds the tree the definitions describe.** The
//!    nearest-neighbour chain is an O(n²) shortcut for an O(n³) search. Here it
//!    is checked against that search — with every cluster distance computed
//!    from its *definition* (the minimum, maximum or mean over member pairs,
//!    and Ward's from the centroids themselves), not from the Lance–Williams
//!    recurrence the implementation uses. Two independent routes to the same
//!    tree, for all four linkages.
//! 2. **A merge is never lower than the merges beneath it.** Monotonicity is
//!    what makes "cut at this height" meaningful, and it is the property that
//!    fails first when a linkage update is wrong.
//! 3. **Every cut is a partition, and the cuts are nested.** k clusters means
//!    k, every point in exactly one, and the cut at k+1 refines the cut at k —
//!    otherwise the slider is not moving through one hierarchy.
//! 4. **The ladder is the silhouette.** Every level of the one-pass scan is
//!    checked against the silhouette computed from scratch at that level.
//! 5. **Planted behaviours come back out.** A log built from several distinct
//!    ways of working, roughened with noise, is separated again.
//! 6. **Every case ends up in exactly one cluster**, and the clusters are
//!    numbered biggest-first *after* the cases whose profile was too rare to
//!    take part in the linkage have joined. The extract-as-a-log feature is
//!    only sound if the clusters partition the log.
//! 7. **The answer does not depend on the order the cases arrived in.**
//!
//! `CLUSTER_CHECK_CASES` raises the case count; the default is what
//! `package.sh` gates on.

use trace_clustering_core::cut::{cut, ladder, silhouette};
use trace_clustering_core::distance::{Condensed, Metric};
use trace_clustering_core::linkage::{build as linkage_build, Linkage, Merge};
use trace_clustering_core::profiles::{Trace, Vector};
use trace_clustering_core::{cluster, Options};

fn cases(default: usize) -> usize {
    std::env::var("CLUSTER_CHECK_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// xorshift64*, so a failing case is reproducible from its seed alone.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

const LINKAGES: [Linkage; 4] =
    [Linkage::Single, Linkage::Complete, Linkage::Average, Linkage::Ward];

// --- an independent oracle ----------------------------------------------

/// Dense coordinates, so the oracle can work from the definitions.
fn coordinates(rng: &mut Rng, n: usize, dims: usize) -> Vec<Vec<f64>> {
    (0..n).map(|_| (0..dims).map(|_| rng.unit()).collect()).collect()
}

fn sparse(points: &[Vec<f64>]) -> Vec<Vector> {
    points
        .iter()
        .map(|row| {
            Vector::new(
                row.iter()
                    .enumerate()
                    .filter(|&(_, &x)| x != 0.0)
                    .map(|(d, &x)| (d as u32, x as f32))
                    .collect(),
            )
        })
        .collect()
}

fn base_distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f64>().sqrt()
}

/// The closest-pair search, with every cluster distance taken from what that
/// linkage *means* rather than from the recurrence the implementation uses.
fn naive(points: &[Vec<f64>], weights: &[u32], method: Linkage) -> Vec<Merge> {
    let n = points.len();
    let base: Vec<Vec<f64>> =
        (0..n).map(|i| (0..n).map(|j| base_distance(&points[i], &points[j])).collect()).collect();
    let mut members: Vec<Option<Vec<usize>>> = (0..n).map(|i| Some(vec![i])).collect();
    let mut node: Vec<usize> = (0..n).collect();
    let weight = |group: &[usize]| group.iter().map(|&i| weights[i].max(1) as f64).sum::<f64>();
    let centroid = |group: &[usize]| {
        let total = weight(group);
        (0..points[0].len())
            .map(|d| group.iter().map(|&i| points[i][d] * weights[i].max(1) as f64).sum::<f64>() / total)
            .collect::<Vec<f64>>()
    };
    let between = |a: &[usize], b: &[usize]| -> f64 {
        let pairs = || a.iter().flat_map(|&i| b.iter().map(move |&j| (i, j)));
        match method {
            Linkage::Single => pairs().map(|(i, j)| base[i][j]).fold(f64::INFINITY, f64::min),
            Linkage::Complete => pairs().map(|(i, j)| base[i][j]).fold(f64::NEG_INFINITY, f64::max),
            Linkage::Average => {
                let total: f64 = pairs()
                    .map(|(i, j)| base[i][j] * weights[i].max(1) as f64 * weights[j].max(1) as f64)
                    .sum();
                total / (weight(a) * weight(b))
            }
            Linkage::Ward => {
                let (wa, wb) = (weight(a), weight(b));
                (2.0 * wa * wb / (wa + wb)).sqrt() * base_distance(&centroid(a), &centroid(b))
            }
        }
    };

    let mut merges: Vec<Merge> = Vec::new();
    for t in 0..(n - 1) {
        let live: Vec<usize> = (0..n).filter(|&i| members[i].is_some()).collect();
        let mut best = (live[0], live[1], f64::INFINITY);
        for (x, &i) in live.iter().enumerate() {
            for &j in &live[(x + 1)..] {
                let d = between(members[i].as_ref().unwrap(), members[j].as_ref().unwrap());
                if d < best.2 - 1e-12 {
                    best = (i, j, d);
                }
            }
        }
        let (i, j, height) = best;
        let (a, b) = (node[i].min(node[j]), node[i].max(node[j]));
        let mut joined = members[i].take().unwrap();
        joined.extend(members[j].take().unwrap());
        let size = joined.iter().map(|&m| weights[m].max(1)).sum();
        members[i] = Some(joined);
        node[i] = n + t;
        merges.push(Merge { left: a as u32, right: b as u32, height: height as f32, size });
    }
    merges
}

fn partition(merges: &[Merge], n: usize, weights: &[u32], k: usize) -> Vec<Vec<usize>> {
    let labels = cut(merges, n, weights, k);
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); k];
    for (i, &label) in labels.iter().enumerate() {
        groups[label as usize].push(i);
    }
    groups.sort();
    groups
}

// --- the invariants -----------------------------------------------------

#[test]
fn the_chain_algorithm_finds_the_tree_the_definitions_describe() {
    let mut rng = Rng(0xC1_57E4_0000_0001);
    let rounds = (cases(600) / 30).max(4);
    for round in 0..rounds {
        let n = 3 + rng.below(12);
        let dims = 1 + rng.below(4);
        let points = coordinates(&mut rng, n, dims);
        let weights: Vec<u32> = (0..n).map(|_| 1 + rng.below(6) as u32).collect();
        let vectors = sparse(&points);

        for method in LINKAGES {
            let mut matrix = Condensed::build(Metric::Euclidean, &vectors, points[0].len());
            let mine = linkage_build(&mut matrix, &weights, method);
            let theirs = naive(&points, &weights, method);

            assert_eq!(mine.len(), theirs.len(), "round {round}, {}", method.id());
            let mut mine_heights: Vec<f32> = mine.iter().map(|m| m.height).collect();
            let mut their_heights: Vec<f32> = theirs.iter().map(|m| m.height).collect();
            mine_heights.sort_by(|l, r| l.partial_cmp(r).unwrap());
            their_heights.sort_by(|l, r| l.partial_cmp(r).unwrap());
            // Where the tolerances come from: the matrix is `f32`, and Ward's
            // recurrence works in *squared* distances, so its error comes back
            // out under a square root — about sqrt(f32::EPSILON), or 3e-4, on
            // heights near zero. The other three are linear in the distances
            // and stay at f32's own precision, which is why 1e-6 holds for
            // them and is the reason `distance` accumulates the squared
            // difference instead of recovering it from the dot product.
            let tolerance = if method == Linkage::Ward { 1e-3 } else { 1e-6 };
            for (a, b) in mine_heights.iter().zip(&their_heights) {
                assert!(
                    (a - b).abs() < tolerance,
                    "round {round}, {}: heights differ, {a} vs {b}", method.id()
                );
            }
            for k in 1..=n {
                assert_eq!(
                    partition(&mine, n, &weights, k),
                    partition(&theirs, n, &weights, k),
                    "round {round}, {}: the two trees disagree at k = {k}", method.id()
                );
            }
        }
    }
}

#[test]
fn a_merge_is_never_lower_than_the_merges_beneath_it() {
    let mut rng = Rng(0x1401_0000_0000_0002);
    for round in 0..(cases(600) / 10).max(10) {
        let n = 2 + rng.below(40);
        let dims = 1 + rng.below(6);
        let points = coordinates(&mut rng, n, dims);
        let vectors = sparse(&points);
        let weights: Vec<u32> = (0..n).map(|_| 1 + rng.below(20) as u32).collect();
        for method in LINKAGES {
            let mut matrix = Condensed::build(Metric::Euclidean, &vectors, points[0].len());
            let merges = linkage_build(&mut matrix, &weights, method);
            for pair in merges.windows(2) {
                assert!(
                    pair[1].height >= pair[0].height - 1e-5,
                    "round {round}, {}: {} then {}", method.id(), pair[0].height, pair[1].height
                );
            }
            let total: u32 = weights.iter().sum();
            if let Some(last) = merges.last() {
                assert_eq!(last.size, total, "the root holds every case");
            }
        }
    }
}

#[test]
fn every_cut_is_a_partition_and_the_cuts_are_nested() {
    let mut rng = Rng(0xCE75_0000_0000_0003);
    for round in 0..(cases(600) / 20).max(6) {
        let n = 2 + rng.below(30);
        let dims = 2 + rng.below(3);
        let points = coordinates(&mut rng, n, dims);
        let vectors = sparse(&points);
        let weights: Vec<u32> = (0..n).map(|_| 1 + rng.below(4) as u32).collect();
        let mut matrix = Condensed::build(Metric::Euclidean, &vectors, points[0].len());
        let merges = linkage_build(&mut matrix, &weights, Linkage::Average);

        for k in 1..=n {
            let labels = cut(&merges, n, &weights, k);
            assert_eq!(labels.len(), n);
            let mut distinct = labels.clone();
            distinct.sort_unstable();
            distinct.dedup();
            assert_eq!(distinct.len(), k, "round {round}: asked for {k} clusters");
            assert_eq!(*distinct.last().unwrap() as usize, k - 1, "labels are 0..k");

            if k > 1 {
                // Nesting: two points together at k are together at k - 1.
                let coarse = cut(&merges, n, &weights, k - 1);
                for i in 0..n {
                    for j in 0..n {
                        if labels[i] == labels[j] {
                            assert_eq!(coarse[i], coarse[j], "round {round}: k = {k} is not a refinement");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_one_pass_ladder_is_the_silhouette_computed_from_scratch() {
    let mut rng = Rng(0x5117_0000_0000_0004);
    for round in 0..(cases(600) / 20).max(6) {
        let n = 3 + rng.below(25);
        let dims = 2 + rng.below(3);
        let points = coordinates(&mut rng, n, dims);
        let vectors = sparse(&points);
        let weights: Vec<u32> = (0..n).map(|_| 1 + rng.below(9) as u32).collect();
        let mut working = Condensed::build(Metric::Euclidean, &vectors, points[0].len());
        let merges = linkage_build(&mut working, &weights, Linkage::Ward);
        let matrix = Condensed::build(Metric::Euclidean, &vectors, points[0].len());
        let scan = ladder(&matrix, &weights, &merges, n);

        for k in 1..=n {
            let labels = cut(&merges, n, &weights, k);
            assert_eq!(scan.labels[k - 1], labels, "round {round}: the ladder cut differently at k = {k}");
            let direct = silhouette(&matrix, &weights, &labels, k);
            assert!(
                (scan.scores[k - 1] - direct.overall).abs() < 1e-9,
                "round {round}, k = {k}: {} vs {}", scan.scores[k - 1], direct.overall
            );
            for i in 0..n {
                assert!((scan.per_point[k - 1][i] - direct.per_point[i]).abs() < 1e-9);
            }
        }
    }
}

// --- end to end ---------------------------------------------------------

/// `shapes` distinct ways of working, each roughened.
fn planted(rng: &mut Rng, shapes: usize, per_shape: usize, noise: f64) -> (Vec<Trace>, Vec<usize>) {
    let templates: Vec<Vec<u32>> = (0..shapes)
        .map(|s| {
            let base = (s as u32) * 3;
            vec![0, base + 1, base + 2, base + 3, 1]
        })
        .collect();
    let mut traces = Vec::new();
    let mut truth = Vec::new();
    for (s, template) in templates.iter().enumerate() {
        for _ in 0..per_shape {
            let mut activities = template.clone();
            if rng.unit() < noise {
                let at = rng.below(activities.len());
                activities.insert(at, 2 + rng.below(3 * shapes) as u32);
            }
            if rng.unit() < noise && activities.len() > 2 {
                let at = 1 + rng.below(activities.len() - 2);
                activities.swap(at, at + 1);
            }
            let start = rng.below(1_000_000) as f64;
            traces.push(Trace {
                case: traces.len() as i32,
                start_ms: start,
                end_ms: start + (activities.len() * 1000) as f64,
                resources: Vec::new(),
                activities,
            });
            truth.push(s);
        }
    }
    (traces, truth)
}

fn names(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("a{i}")).collect()
}

#[test]
fn planted_behaviours_come_back_out() {
    let mut rng = Rng(0xF1A7_0000_0000_0005);
    let rounds = (cases(600) / 60).max(4);
    for round in 0..rounds {
        let shapes = 2 + rng.below(3);
        let per_shape = 20 + rng.below(30);
        let (traces, truth) = planted(&mut rng, shapes, per_shape, 0.15);
        let options = Options { clusters: shapes, ..Options::default() };
        let result = cluster(&traces, &names(3 * shapes + 4), &[], &options);

        assert_eq!(result.clusters.len(), shapes, "round {round}");
        // Purity: how much of each cluster is a single planted behaviour.
        let mut agreed = 0usize;
        for group in &result.clusters {
            let mut tally = vec![0usize; shapes];
            for &case in &group.case_ids {
                tally[truth[case as usize]] += 1;
            }
            agreed += tally.iter().copied().max().unwrap_or(0);
        }
        let purity = agreed as f64 / traces.len() as f64;
        assert!(purity > 0.9, "round {round}: {shapes} planted behaviours, purity {purity:.3}");
    }
}

#[test]
fn every_case_ends_up_in_exactly_one_cluster() {
    let mut rng = Rng(0x0E3C_0000_0000_0006);
    for round in 0..(cases(600) / 60).max(4) {
        let shapes = 2 + rng.below(4);
        let per_shape = 15 + rng.below(25);
        let (traces, _) = planted(&mut rng, shapes, per_shape, 0.4);
        // A cap far below the number of profiles, so most cases reach their
        // cluster through the nearest-medoid assignment rather than the tree.
        let options = Options { clusters: shapes, max_points: 8, ..Options::default() };
        let result = cluster(&traces, &names(3 * shapes + 4), &[], &options);

        let mut seen: Vec<i32> = result.clusters.iter().flat_map(|c| c.case_ids.clone()).collect();
        let total = seen.len();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), total, "round {round}: a case is in two clusters");
        assert_eq!(seen.len(), traces.len(), "round {round}: a case is in none");
        assert_eq!(
            result.clusters.iter().map(|c| c.cases).sum::<u32>(),
            traces.len() as u32,
            "round {round}: the reported sizes do not add up"
        );
        assert!(result.stats.assigned > 0, "round {round}: the cap should have left profiles out");
        assert_eq!(result.stats.clustered, 8.min(result.stats.profiles));

        // Numbered biggest-first, counting the cases assigned after the tree
        // was built — the panel says "Cluster 1" is the biggest, and the tree
        // colours by the same numbers.
        for (i, group) in result.clusters.iter().enumerate() {
            assert_eq!(group.id as usize, i, "round {round}: cluster ids are not their positions");
            assert_eq!(group.cases as usize, group.case_ids.len(), "round {round}");
        }
        assert!(
            result.clusters.windows(2).all(|pair| pair[0].cases >= pair[1].cases),
            "round {round}: clusters are not ordered biggest first"
        );
    }
}

#[test]
fn the_answer_does_not_depend_on_the_order_the_cases_arrived_in() {
    let mut rng = Rng(0x0DD3_0000_0000_0007);
    for round in 0..(cases(600) / 100).max(3) {
        let shapes = 3;
        let (traces, _) = planted(&mut rng, shapes, 25, 0.2);
        let options = Options { clusters: shapes, ..Options::default() };
        let straight = cluster(&traces, &names(3 * shapes + 4), &[], &options);

        let mut shuffled = traces.clone();
        for i in (1..shuffled.len()).rev() {
            let j = rng.below(i + 1);
            shuffled.swap(i, j);
        }
        let mixed = cluster(&shuffled, &names(3 * shapes + 4), &[], &options);

        let sets = |result: &trace_clustering_core::Clustering| {
            let mut all: Vec<Vec<i32>> = result.clusters.iter().map(|c| c.case_ids.clone()).collect();
            all.sort();
            all
        };
        assert_eq!(sets(&straight), sets(&mixed), "round {round}: the same log, clustered differently");
    }
}
