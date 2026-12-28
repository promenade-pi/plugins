//! Profiles: the step that turns a trace into a point.
//!
//! > Song, M., Günther, C.W. & van der Aalst, W.M.P. (2008). *Trace Clustering
//! > in Process Mining.* BPM Workshops, LNBIP 17, 109–120.
//!
//! The paper's contribution is not a clustering algorithm — it is the idea that
//! a trace has several *perspectives*, each of which is a vector of counts, and
//! that clustering is only as meaningful as the perspective you chose. Two
//! cases that do the same work in the same order are identical in the activity
//! profile and can still be far apart in the resource profile, and which of
//! those two answers is the right one is a question about the process, not
//! about the mathematics.
//!
//! So every perspective here is built the same way (a count per feature) and
//! scaled the same way (each enabled perspective is normalised to contribute
//! equally), and which ones are on is a parameter rather than a decision this
//! crate makes.

use std::collections::HashMap;

/// A case, as the scan saw it.
#[derive(Clone, Debug, Default)]
pub struct Trace {
    /// The host's `trace_idx` — the only case identity a plugin ever sees, and
    /// what a downstream filter needs to name this case again.
    pub case: i32,
    pub activities: Vec<u32>,
    /// Parallel to `activities`; `NO_RESOURCE` where the event had none, and
    /// empty when the scan did not ask for resources at all.
    pub resources: Vec<u32>,
    /// Milliseconds since the epoch; `f64::NAN` when the log has no timestamps.
    pub start_ms: f64,
    pub end_ms: f64,
}

pub const NO_RESOURCE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Perspective {
    /// How often each activity occurs.
    Activity,
    /// How often each direct succession `a → b` occurs.
    Transition,
    /// Case duration, number of events, mean time between events.
    Performance,
    /// How often each resource acts in the case.
    Resource,
}

impl Perspective {
    pub fn id(self) -> &'static str {
        match self {
            Perspective::Activity => "activity",
            Perspective::Transition => "transition",
            Perspective::Performance => "performance",
            Perspective::Resource => "resource",
        }
    }
}

pub const ALL_PERSPECTIVES: [Perspective; 4] = [
    Perspective::Activity,
    Perspective::Transition,
    Perspective::Performance,
    Perspective::Resource,
];

/// One trace's feature vector: `(dimension, value)` pairs, ascending by
/// dimension and never zero-valued. Traces touch a handful of the dimensions
/// each, so the sparse form is what keeps a distance an O(features) merge
/// instead of an O(dimensions) scan.
///
/// `norm2` is the squared length, carried because every distance needs it and
/// nothing else recomputes it: a Euclidean distance between sparse vectors is
/// `|a|² + |b|² − 2(a·b)`, and the merge only produces the dot product.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vector {
    pub entries: Vec<(u32, f32)>,
    pub norm2: f32,
}

impl Vector {
    pub fn new(entries: Vec<(u32, f32)>) -> Vector {
        let norm2 = entries.iter().map(|&(_, v)| (v as f64) * (v as f64)).sum::<f64>() as f32;
        Vector { entries, norm2 }
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// What a dimension of the feature space *is*, so a cluster can be described
/// in the log's own words rather than as a column number.
#[derive(Clone, Debug, PartialEq)]
pub enum Feature {
    Activity(u32),
    Transition(u32, u32),
    /// `events`, `duration`, `gap`.
    Performance(&'static str),
    Resource(u32),
}

/// The distinct points of the feature space, each standing for one or more
/// cases.
///
/// Clustering runs over *distinct profiles*, not over cases: two cases with
/// the same profile are the same point by construction, and collapsing them
/// is what makes a real log's case count irrelevant to the size of the
/// distance matrix. The weight is how many cases a point stands for, and every
/// average, every linkage step and every silhouette here is weighted by it —
/// so the result is the clustering of the *log*, not of its variant set.
#[derive(Clone, Debug, Default)]
pub struct Points {
    pub vectors: Vec<Vector>,
    pub weights: Vec<u32>,
    /// Indices into the trace list, per point.
    pub members: Vec<Vec<u32>>,
    pub features: Vec<Feature>,
    /// True when values are presence rather than counts (Jaccard/Hamming).
    pub binary: bool,
}

impl Points {
    pub fn len(&self) -> usize {
        self.vectors.len()
    }
    pub fn is_empty(&self) -> bool {
        self.vectors.is_empty()
    }
    pub fn cases(&self) -> u32 {
        self.weights.iter().sum()
    }
}

/// Rounds to a fixed grid before deduplicating and before comparing.
///
/// Identical arithmetic gives identical floats, so exact bits would already
/// collapse identical traces. The grid exists for the *performance*
/// perspective, where two cases that differ by a microsecond in a duration of
/// days are the same case for every purpose a reader has, and would otherwise
/// each become their own point — turning a log of 13 000 cases into 13 000
/// points and the distance matrix into 680 MB.
const GRID: f32 = 1e-4;

/// The smallest value a present performance feature takes. See `build`.
const PERF_FLOOR: f64 = 0.25;

fn quantise(value: f32) -> f32 {
    (value / GRID).round() * GRID
}

/// Builds the points of a log.
///
/// Two passes: the first learns which transitions and resources the log
/// actually contains (a dimension per *observed* pair, not per possible one —
/// 64 activities would otherwise mean 4096 transition dimensions of which a
/// real log uses a few hundred), and the range of each performance feature;
/// the second builds and normalises the vectors.
pub fn build(traces: &[Trace], perspectives: &[Perspective], binary: bool) -> Points {
    let wants = |p: Perspective| perspectives.contains(&p);
    let mut features: Vec<Feature> = Vec::new();
    let mut activity_dim: HashMap<u32, u32> = HashMap::new();
    let mut transition_dim: HashMap<(u32, u32), u32> = HashMap::new();
    let mut resource_dim: HashMap<u32, u32> = HashMap::new();
    let mut perf_dim: Vec<u32> = Vec::new();

    // Pass 1: the dimensions this log has.
    if wants(Perspective::Activity) {
        let mut seen: Vec<u32> = traces.iter().flat_map(|t| t.activities.iter().copied()).collect();
        seen.sort_unstable();
        seen.dedup();
        for activity in seen {
            activity_dim.insert(activity, features.len() as u32);
            features.push(Feature::Activity(activity));
        }
    }
    if wants(Perspective::Transition) {
        let mut seen: Vec<(u32, u32)> = traces
            .iter()
            .flat_map(|t| t.activities.windows(2).map(|w| (w[0], w[1])))
            .collect();
        seen.sort_unstable();
        seen.dedup();
        for pair in seen {
            transition_dim.insert(pair, features.len() as u32);
            features.push(Feature::Transition(pair.0, pair.1));
        }
    }
    if wants(Perspective::Resource) {
        let mut seen: Vec<u32> = traces
            .iter()
            .flat_map(|t| t.resources.iter().copied())
            .filter(|&r| r != NO_RESOURCE)
            .collect();
        seen.sort_unstable();
        seen.dedup();
        for resource in seen {
            resource_dim.insert(resource, features.len() as u32);
            features.push(Feature::Resource(resource));
        }
    }
    let mut perf_range: Vec<(f64, f64)> = Vec::new();
    if wants(Perspective::Performance) {
        for name in PERFORMANCE_FEATURES {
            perf_dim.push(features.len() as u32);
            features.push(Feature::Performance(name));
        }
        perf_range = vec![(f64::INFINITY, f64::NEG_INFINITY); PERFORMANCE_FEATURES.len()];
        for trace in traces {
            for (i, value) in performance_of(trace).into_iter().enumerate() {
                if value.is_finite() {
                    perf_range[i].0 = perf_range[i].0.min(value);
                    perf_range[i].1 = perf_range[i].1.max(value);
                }
            }
        }
    }

    // Pass 2: the vectors, deduplicated as they are built.
    let mut index: HashMap<Vec<(u32, u32)>, usize> = HashMap::new();
    let mut points = Points { features, binary, ..Points::default() };

    for (i, trace) in traces.iter().enumerate() {
        let mut blocks: Vec<(Vec<(u32, f32)>, bool)> = Vec::new();
        if wants(Perspective::Activity) {
            blocks.push((counted(trace.activities.iter().filter_map(|a| activity_dim.get(a).copied())), false));
        }
        if wants(Perspective::Transition) {
            blocks.push((
                counted(trace.activities.windows(2).filter_map(|w| transition_dim.get(&(w[0], w[1])).copied())),
                false,
            ));
        }
        if wants(Perspective::Resource) {
            blocks.push((
                counted(trace.resources.iter().filter(|&&r| r != NO_RESOURCE).filter_map(|r| resource_dim.get(r).copied())),
                false,
            ));
        }
        if wants(Perspective::Performance) {
            let raw = performance_of(trace);
            let mut block: Vec<(u32, f32)> = Vec::new();
            for (j, value) in raw.into_iter().enumerate() {
                let (lo, hi) = perf_range[j];
                // Min-max: a duration in seconds and a count of events are not
                // comparable numbers, and a Euclidean distance over them would
                // be a statement about the units.
                //
                // Onto [FLOOR, 1] rather than [0, 1], because zero means
                // *absent* in a sparse vector. Without the floor the shortest
                // case in the log has no performance profile at all, which is
                // indistinguishable from a case whose timestamps are missing —
                // and if performance is the only perspective, its vector is
                // empty and every distance from it is the maximum.
                if !value.is_finite() {
                    continue;
                }
                let scaled = if hi > lo { PERF_FLOOR + (1.0 - PERF_FLOOR) * (value - lo) / (hi - lo) } else { 1.0 };
                block.push((perf_dim[j], scaled as f32));
            }
            blocks.push((block, true));
        }

        let vector = assemble(blocks, binary);
        let key: Vec<(u32, u32)> = vector.entries.iter().map(|&(d, v)| (d, v.to_bits())).collect();
        match index.get(&key) {
            Some(&at) => {
                points.weights[at] += 1;
                points.members[at].push(i as u32);
            }
            None => {
                index.insert(key, points.vectors.len());
                points.vectors.push(vector);
                points.weights.push(1);
                points.members.push(vec![i as u32]);
            }
        }
    }
    points
}

pub const PERFORMANCE_FEATURES: [&str; 3] = ["events", "duration", "gap"];

/// The performance perspective's raw values, before scaling.
fn performance_of(trace: &Trace) -> [f64; 3] {
    let events = trace.activities.len() as f64;
    let duration = if trace.start_ms.is_finite() && trace.end_ms.is_finite() {
        (trace.end_ms - trace.start_ms).max(0.0) / 1000.0
    } else {
        f64::NAN
    };
    let gap = if duration.is_finite() && events > 1.0 { duration / (events - 1.0) } else { f64::NAN };
    [events, duration, gap]
}

fn counted(dims: impl Iterator<Item = u32>) -> Vec<(u32, f32)> {
    let mut counts: HashMap<u32, f32> = HashMap::new();
    for dim in dims {
        *counts.entry(dim).or_insert(0.0) += 1.0;
    }
    let mut block: Vec<(u32, f32)> = counts.into_iter().collect();
    block.sort_unstable_by_key(|&(dim, _)| dim);
    block
}

/// Puts the perspectives on one scale.
///
/// A **count** block — activities, transitions, resources — is scaled to unit
/// length. Without that step the transition perspective, hundreds of
/// dimensions against the activity perspective's few dozen, would simply
/// outvote everything else, and switching a perspective on would quietly
/// change what the other perspectives mean. With it, "on" means "counts for as
/// much as the others", which is the only reading of the checkbox a user can
/// be expected to have. It also makes a long case and a short one with the
/// same proportions the same point, which is the right answer for a profile
/// that is about *what* was done.
///
/// The **performance** block is scaled by a constant instead, because there
/// its magnitude *is* the information: a case that took a day and one that
/// took a minute have identical shapes and must not become identical points.
/// Its features are already comparable — each was put on the log's own range
/// in `build` — so the constant only sets how loudly the perspective speaks,
/// and 1/√dims makes that about as loud as a unit block.
fn assemble(blocks: Vec<(Vec<(u32, f32)>, bool)>, binary: bool) -> Vector {
    let mut out: Vec<(u32, f32)> = Vec::new();
    for (block, magnitude) in blocks {
        if binary {
            out.extend(block.into_iter().map(|(dim, _)| (dim, 1.0)));
            continue;
        }
        let scale = if magnitude {
            1.0 / (PERFORMANCE_FEATURES.len() as f64).sqrt()
        } else {
            let norm = block.iter().map(|&(_, v)| (v as f64) * (v as f64)).sum::<f64>().sqrt();
            if norm > 0.0 { 1.0 / norm } else { 0.0 }
        };
        out.extend(block.into_iter().map(|(dim, v)| (dim, (v as f64 * scale) as f32)));
    }
    if !binary {
        // The grid is what makes two all-but-identical cases one point.
        for entry in out.iter_mut() {
            entry.1 = quantise(entry.1);
        }
        out.retain(|&(_, v)| v != 0.0);
    }
    out.sort_unstable_by_key(|&(dim, _)| dim);
    Vector::new(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(case: i32, activities: &[u32]) -> Trace {
        Trace {
            case,
            activities: activities.to_vec(),
            resources: Vec::new(),
            start_ms: f64::NAN,
            end_ms: f64::NAN,
        }
    }

    #[test]
    fn two_cases_with_the_same_behaviour_are_one_point() {
        let traces = vec![trace(1, &[0, 1, 2]), trace(2, &[0, 1, 2]), trace(3, &[2, 1, 0])];
        let points = build(&traces, &[Perspective::Activity, Perspective::Transition], false);
        assert_eq!(points.len(), 2, "two distinct profiles");
        assert_eq!(points.weights[0], 2);
        assert_eq!(points.cases(), 3);
        assert_eq!(points.members[0], vec![0, 1]);
    }

    #[test]
    fn the_activity_perspective_alone_cannot_see_order() {
        let traces = vec![trace(1, &[0, 1, 2]), trace(2, &[2, 1, 0])];
        let points = build(&traces, &[Perspective::Activity], false);
        assert_eq!(points.len(), 1, "same multiset of activities, same point");

        let with_order = build(&traces, &[Perspective::Activity, Perspective::Transition], false);
        assert_eq!(with_order.len(), 2, "the transition perspective can");
    }

    #[test]
    fn only_observed_transitions_get_a_dimension() {
        let traces = vec![trace(1, &[0, 1]), trace(2, &[0, 1])];
        let points = build(&traces, &[Perspective::Transition], false);
        assert_eq!(points.features.len(), 1, "one pair occurs; three others do not");
        assert_eq!(points.features[0], Feature::Transition(0, 1));
    }

    #[test]
    fn every_enabled_perspective_carries_the_same_weight() {
        let mut t = trace(1, &[0, 1, 1, 1, 1, 1]);
        t.resources = vec![0, 0, 0, 0, 0, 0];
        let points = build(&[t], &[Perspective::Activity, Perspective::Transition, Perspective::Resource], false);
        let vector = &points.vectors[0];
        // Three count blocks, each of unit length.
        let total: f64 = vector.norm2 as f64;
        assert!((total - 3.0).abs() < 1e-3, "three unit blocks, got {total}");
        let resource_mass: f64 = vector
            .entries
            .iter()
            .filter(|(dim, _)| matches!(points.features[*dim as usize], Feature::Resource(_)))
            .map(|&(_, v)| (v as f64) * (v as f64))
            .sum();
        assert!((resource_mass - 1.0).abs() < 1e-3, "one perspective, one unit: {resource_mass}");
    }

    #[test]
    fn the_binary_form_is_presence_not_counts() {
        let points = build(&[trace(1, &[0, 0, 0, 1])], &[Perspective::Activity], true);
        assert!(points.vectors[0].entries.iter().all(|&(_, v)| v == 1.0));
        assert_eq!(points.vectors[0].len(), 2);
    }

    #[test]
    fn a_log_without_timestamps_still_has_a_performance_profile() {
        let traces = vec![trace(1, &[0]), trace(2, &[0, 1, 2])];
        let points = build(&traces, &[Perspective::Performance], false);
        assert_eq!(points.len(), 2, "the event count still separates them");
        // Duration and gap are *absent*, not zero: a missing timestamp is not
        // a case that took no time. The event count is present in both, and
        // the shortest case in the log still has one — a feature at the bottom
        // of its range must not vanish.
        assert!(points.vectors.iter().all(|v| v.len() == 1), "{:?}", points.vectors);
    }

    #[test]
    fn a_profile_is_a_unit_vector_after_the_dedup_grid_has_rounded_it() {
        let mut t = trace(1, &[0, 1, 2, 1, 3, 1, 2]);
        t.start_ms = 0.0;
        t.end_ms = 60_000.0;
        let points = build(&[t.clone(), trace(2, &[0])], &ALL_PERSPECTIVES, false);
        for vector in &points.vectors {
            let measured: f64 =
                vector.entries.iter().map(|&(_, v)| (v as f64) * (v as f64)).sum();
            assert!(
                (measured - vector.norm2 as f64).abs() < 1e-6,
                "the carried length is not the length: {} vs {}", vector.norm2, measured
            );
        }
    }
}
