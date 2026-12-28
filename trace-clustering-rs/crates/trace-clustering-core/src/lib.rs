//! Trace clustering: one log becomes several, by how its cases behave.
//!
//! > Song, M., Günther, C.W. & van der Aalst, W.M.P. (2008). *Trace Clustering
//! > in Process Mining.* BPM Workshops, LNBIP 17, 109–120.
//!
//! A discovered model of a log that contains three different ways of working
//! is a model of none of them: every path of all three is in it, joined by
//! choices nobody ever makes. Clustering is the answer that does not require
//! knowing the three in advance — group the cases by how they behave, and mine
//! each group on its own.
//!
//! The pipeline is the paper's: a trace becomes a **profile** (`profiles`), a
//! pair of profiles has a **distance** (`distance`), and the distances build a
//! **merge tree** (`linkage`) that can be **cut** anywhere (`cut`). Each step
//! is a parameter rather than a decision, because which cases count as similar
//! is a question about the process and not one this crate can answer.
//!
//! Pure Rust: no wasm, no host types. `../../src/lib.rs` is the thin kernel
//! that feeds this the event stream and serialises the result back.

pub mod cut;
pub mod distance;
pub mod linkage;
pub mod profiles;

use cut::{ladder, medoid, Ladder};
use distance::{Condensed, Metric};
use linkage::{Linkage, Merge};
use profiles::{Feature, Perspective, Trace, Vector};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Options {
    pub perspectives: Vec<Perspective>,
    pub metric: Metric,
    pub linkage: Linkage,
    /// The cut to report. `0` means "the one with the best silhouette".
    pub clusters: usize,
    /// How many distinct profiles may take part in the linkage itself.
    pub max_points: usize,
    /// The largest cut the quality scan considers.
    pub max_k: usize,
    /// How many merges the reported dendrogram keeps.
    pub dendrogram: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            perspectives: vec![Perspective::Activity, Perspective::Transition],
            metric: Metric::Euclidean,
            linkage: Linkage::Ward,
            clusters: 0,
            max_points: 3_000,
            max_k: 12,
            dendrogram: 120,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trait {
    /// The feature in the log's own words, e.g. an activity name.
    pub feature: String,
    pub kind: String,
    /// Mean occurrences per case, inside the cluster and over the whole log.
    pub in_cluster: f64,
    pub in_log: f64,
    /// `in_cluster / in_log`, above 1 for over-represented.
    pub lift: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cluster {
    pub id: u32,
    pub label: String,
    pub cases: u32,
    pub share: f64,
    /// Distinct profiles in the cluster.
    pub profiles: u32,
    pub silhouette: f64,
    pub events: f64,
    pub duration_secs: Option<f64>,
    /// The activity sequence of the most central case.
    pub medoid: Vec<String>,
    pub medoid_cases: u32,
    pub distinguishing: Vec<Trait>,
    /// `trace_idx` of every case in the cluster, ascending — the ids a filter
    /// needs to turn this cluster back into a log.
    pub case_ids: Vec<i32>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: u32,
    pub left: Option<u32>,
    pub right: Option<u32>,
    pub height: f64,
    pub cases: u32,
    /// The cluster this node falls in at the current cut, when it falls in
    /// exactly one.
    pub cluster: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dendrogram {
    pub nodes: Vec<Node>,
    pub root: Option<u32>,
    pub cut_height: f64,
    /// True when the tree shown is the top of a larger one.
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityPoint {
    pub k: usize,
    pub silhouette: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub traces: u32,
    pub events: u32,
    pub activities: usize,
    /// Distinct profiles the log has.
    pub profiles: usize,
    /// Profiles that took part in the linkage.
    pub clustered: usize,
    /// Cases that joined the nearest cluster afterwards, because their profile
    /// was outside the linkage.
    pub assigned: u32,
    pub clusters: usize,
    /// `"silhouette"` when this crate chose the cut, `"you"` when it was given.
    pub chosen_by: String,
    pub silhouette: f64,
    pub metric: String,
    pub linkage: String,
    pub perspectives: Vec<String>,
    pub dimensions: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clustering {
    pub clusters: Vec<Cluster>,
    pub dendrogram: Dendrogram,
    pub quality: Vec<QualityPoint>,
    pub stats: Stats,
}

/// Everything the expensive half produced, so a change of cut costs a cut.
///
/// The distance matrix and the merge tree depend on the perspectives, the
/// metric and the linkage; the number of clusters does not. Holding this
/// between calls is what makes the cluster-count slider instant on a log where
/// building the tree took seconds.
pub struct Model {
    pub points: profiles::Points,
    pub matrix: Condensed,
    pub merges: Vec<Merge>,
    pub ladder: Ladder,
    /// Indices into the full point list, for the points that were clustered.
    pub kept: Vec<usize>,
    /// The rest, with the point they are nearest to resolved later.
    pub outside: Vec<usize>,
    pub dimensions: usize,
}

/// The expensive half: profiles, distances and the merge tree.
pub fn build(traces: &[Trace], options: &Options) -> Model {
    let points = profiles::build(traces, &options.perspectives, options.metric.binary());
    let dimensions = points.features.len();

    // Which profiles take part in the linkage. The matrix is quadratic in this
    // number, so it has to be bounded by something; the most common profiles
    // are kept, because a cluster is a statement about how the log usually
    // behaves and a profile seen once cannot found one. Everything left out is
    // assigned to its nearest cluster afterwards and counted in `stats`, so
    // the approximation is visible rather than silent.
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.sort_by(|&l, &r| points.weights[r].cmp(&points.weights[l]).then(l.cmp(&r)));
    let cap = options.max_points.max(2);
    let mut kept: Vec<usize> = order.iter().copied().take(cap).collect();
    let outside: Vec<usize> = order.iter().copied().skip(cap).collect();
    kept.sort_unstable();

    let vectors: Vec<Vector> = kept.iter().map(|&i| points.vectors[i].clone()).collect();
    let weights: Vec<u32> = kept.iter().map(|&i| points.weights[i]).collect();
    let matrix = Condensed::build(options.metric, &vectors, dimensions);
    // `linkage::build` overwrites the matrix with cluster-to-cluster
    // distances, and the cut, the silhouettes and the medoids all need the
    // original point-to-point ones. Copying is the cheap way round: the
    // distances cost a sparse merge each to compute and a memcpy to duplicate.
    let mut working = matrix.clone();
    let merges = linkage::build(&mut working, &weights, options.linkage);
    let ladder = ladder(&matrix, &weights, &merges, options.max_k.clamp(1, kept.len().max(1)));

    Model { points, matrix, merges, ladder, kept, outside, dimensions }
}

/// The cheap half: cut the tree and describe what came out.
pub fn finish(
    model: &Model, traces: &[Trace], names: &[String], resources: &[String], options: &Options,
) -> Clustering {
    let n = model.kept.len();
    let weights: Vec<u32> = model.kept.iter().map(|&i| model.points.weights[i]).collect();
    let cases_total: u32 = model.points.cases();
    let available = model.ladder.scores.len();
    let chosen = if options.clusters == 0 {
        model.ladder.best_k(2)
    } else {
        options.clusters.clamp(1, available.max(1))
    };
    let labels = model.ladder.labels.get(chosen - 1).cloned().unwrap_or_else(|| vec![0; n]);
    let per_point = model.ladder.per_point.get(chosen - 1).cloned().unwrap_or_else(|| vec![0.0; n]);
    let k = labels.iter().copied().max().map(|m| m as usize + 1).unwrap_or(0);

    // Every case, by cluster. Points inside the linkage carry their label;
    // points outside it join the cluster whose medoid they are nearest to.
    let medoids: Vec<Option<usize>> =
        (0..k).map(|c| medoid(&model.matrix, &weights, &labels, c as u32)).collect();
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); k.max(1)];
    for (slot, &point) in model.kept.iter().enumerate() {
        members[labels[slot] as usize].extend(model.points.members[point].iter().copied());
    }
    let mut assigned = 0u32;
    #[allow(clippy::needless_range_loop)]
    for &point in &model.outside {
        let vector = &model.points.vectors[point];
        let nearest = (0..k)
            .filter_map(|c| medoids[c].map(|m| (c, m)))
            .map(|(c, m)| {
                let d = distance::distance(
                    options.metric, vector, &model.points.vectors[model.kept[m]], model.dimensions,
                );
                (c, d)
            })
            .min_by(|l, r| l.1.partial_cmp(&r.1).unwrap_or(std::cmp::Ordering::Equal).then(l.0.cmp(&r.0)))
            .map(|(c, _)| c)
            .unwrap_or(0);
        if k > 0 {
            members[nearest].extend(model.points.members[point].iter().copied());
            assigned += model.points.weights[point];
        }
    }

    // Renumber biggest-first, *after* the leftover profiles have joined.
    //
    // The cut numbers its clusters by the cases inside the tree, which is all
    // it can see; the cases assigned afterwards can change that order. Without
    // this, a panel that promises "Cluster 1 is the biggest" would list
    // Cluster 2 first and look broken — and the tree, which colours by these
    // same numbers, would disagree with the list.
    let mut order: Vec<usize> = (0..k).collect();
    order.sort_by(|&l, &r| members[r].len().cmp(&members[l].len()).then(l.cmp(&r)));
    let mut renumber = vec![0u32; k.max(1)];
    for (rank, &old) in order.iter().enumerate() {
        renumber[old] = rank as u32;
    }
    let labels: Vec<u32> = labels.iter().map(|&c| renumber[c as usize]).collect();
    let medoids: Vec<Option<usize>> = order.iter().map(|&old| medoids[old]).collect();
    let members: Vec<Vec<u32>> = order.iter().map(|&old| members[old].clone()).collect();

    let log_means = mean_counts(traces, (0..traces.len() as u32).collect::<Vec<_>>().as_slice(), names, resources, &model.points.features);
    let mut clusters: Vec<Cluster> = Vec::new();
    for c in 0..k {
        let mut case_ids: Vec<i32> = members[c].iter().map(|&t| traces[t as usize].case).collect();
        case_ids.sort_unstable();
        let cases = case_ids.len() as u32;
        let events: f64 = if cases > 0 {
            members[c].iter().map(|&t| traces[t as usize].activities.len() as f64).sum::<f64>() / cases as f64
        } else {
            0.0
        };
        let durations: Vec<f64> = members[c]
            .iter()
            .filter_map(|&t| {
                let trace = &traces[t as usize];
                (trace.start_ms.is_finite() && trace.end_ms.is_finite())
                    .then(|| (trace.end_ms - trace.start_ms).max(0.0) / 1000.0)
            })
            .collect();
        let medoid_point = medoids[c].map(|slot| model.kept[slot]);
        let medoid_trace = medoid_point.and_then(|p| model.points.members[p].first().copied());
        let profiles_in = model.kept.iter().enumerate().filter(|&(slot, _)| labels[slot] as usize == c).count();
        let silhouette = weighted_mean(
            model.kept.iter().enumerate().filter(|&(slot, _)| labels[slot] as usize == c)
                .map(|(slot, &_p)| (per_point[slot], weights[slot] as f64)),
        );

        clusters.push(Cluster {
            id: c as u32,
            label: format!("Cluster {}", c + 1),
            cases,
            share: if cases_total > 0 { cases as f64 / cases_total as f64 } else { 0.0 },
            profiles: profiles_in as u32,
            silhouette,
            events,
            duration_secs: (!durations.is_empty())
                .then(|| durations.iter().sum::<f64>() / durations.len() as f64),
            medoid: medoid_trace
                .map(|t| traces[t as usize].activities.iter().map(|&a| name_of(names, a)).collect())
                .unwrap_or_default(),
            medoid_cases: medoid_point.map(|p| model.points.weights[p]).unwrap_or(0),
            distinguishing: distinguishing(
                &mean_counts(traces, &members[c], names, resources, &model.points.features),
                &log_means,
            ),
            case_ids,
        });
    }

    let quality: Vec<QualityPoint> = (2..=available)
        .map(|k| QualityPoint { k, silhouette: model.ladder.scores[k - 1] })
        .collect();

    Clustering {
        dendrogram: dendrogram(model, &labels, chosen, options.dendrogram),
        stats: Stats {
            traces: cases_total,
            events: traces.iter().map(|t| t.activities.len() as u32).sum(),
            activities: names.len(),
            profiles: model.points.len(),
            clustered: n,
            assigned,
            clusters: k,
            chosen_by: if options.clusters == 0 { "silhouette".into() } else { "you".into() },
            silhouette: model.ladder.scores.get(chosen - 1).copied().unwrap_or(0.0),
            metric: options.metric.id().into(),
            linkage: options.linkage.id().into(),
            perspectives: options.perspectives.iter().map(|p| p.id().to_string()).collect(),
            dimensions: model.dimensions,
        },
        clusters,
        quality,
    }
}

fn name_of(names: &[String], activity: u32) -> String {
    names.get(activity as usize).cloned().unwrap_or_else(|| format!("#{activity}"))
}

fn weighted_mean(values: impl Iterator<Item = (f64, f64)>) -> f64 {
    let (sum, weight) = values.fold((0.0, 0.0), |(s, w), (value, weight)| (s + value * weight, w + weight));
    if weight > 0.0 { sum / weight } else { 0.0 }
}

/// Mean occurrences per case, for every feature a reader can name.
///
/// Transitions are deliberately left out: "a → b happens 0.8 times per case"
/// is true and unreadable, and the activities and resources already say what
/// a cluster is about.
fn mean_counts(
    traces: &[Trace], members: &[u32], names: &[String], resources: &[String], features: &[Feature],
) -> HashMap<String, (String, f64)> {
    let mut totals: HashMap<String, (String, f64)> = HashMap::new();
    if members.is_empty() {
        return totals;
    }
    let wants_resources = features.iter().any(|f| matches!(f, Feature::Resource(_)));
    for &t in members {
        let trace = &traces[t as usize];
        for &activity in &trace.activities {
            totals.entry(name_of(names, activity)).or_insert(("activity".into(), 0.0)).1 += 1.0;
        }
        if wants_resources {
            for &resource in trace.resources.iter().filter(|&&r| r != profiles::NO_RESOURCE) {
                let name = resources.get(resource as usize).cloned().unwrap_or_else(|| format!("#{resource}"));
                totals.entry(name).or_insert(("resource".into(), 0.0)).1 += 1.0;
            }
        }
    }
    let cases = members.len() as f64;
    for value in totals.values_mut() {
        value.1 /= cases;
    }
    totals
}

/// What this cluster does that the log does not.
///
/// The ratio, not the difference: an activity that happens once in every case
/// of the cluster and once in every case of the log says nothing, however
/// common it is, and one that happens in this cluster only says everything,
/// however rare.
///
/// The two directions are taken separately rather than from one ranking.
/// Ranking by how far from ordinary a feature is puts *absences* at the top of
/// every list — a ratio of zero is infinitely far from one, and a small
/// cluster is mostly made of things it does not do — so a single list says
/// nothing but "this cluster is short". What a cluster does is at least as
/// much of the answer, so each direction gets its own places.
fn distinguishing(
    cluster: &HashMap<String, (String, f64)>, log: &HashMap<String, (String, f64)>,
) -> Vec<Trait> {
    const EPSILON: f64 = 1e-3;
    let mut traits: Vec<Trait> = log
        .iter()
        .filter(|(_, (_, in_log))| *in_log >= 0.02)
        .map(|(feature, (kind, in_log))| {
            let in_cluster = cluster.get(feature).map(|v| v.1).unwrap_or(0.0);
            Trait {
                feature: feature.clone(),
                kind: kind.clone(),
                in_cluster,
                in_log: *in_log,
                lift: (in_cluster + EPSILON) / (in_log + EPSILON),
            }
        })
        .collect();
    traits.sort_by(|l, r| {
        r.lift.ln().abs().partial_cmp(&l.lift.ln().abs()).unwrap_or(std::cmp::Ordering::Equal)
            .then(l.feature.cmp(&r.feature))
    });
    traits.retain(|t| (t.lift - 1.0).abs() > 0.05);
    let (mut over, under): (Vec<Trait>, Vec<Trait>) = traits.into_iter().partition(|t| t.lift > 1.0);
    over.truncate(3);
    over.extend(under.into_iter().take(3));
    over
}

/// The top of the merge tree, as something a view can draw.
///
/// A log of thousands of profiles has thousands of merges, and a picture of
/// all of them is a black band. The last `keep` merges are the ones a reader
/// is actually choosing between, so everything below them is summarised as a
/// leaf that says how many cases hang off it — the same truncation a
/// statistics package offers, and stated in the payload so a view can say the
/// picture is a top.
fn dendrogram(model: &Model, labels: &[u32], k: usize, keep: usize) -> Dendrogram {
    let n = model.kept.len();
    let merges = &model.merges;
    if merges.is_empty() {
        return Dendrogram::default();
    }
    let keep = keep.clamp(1, merges.len());
    let first = merges.len() - keep;

    // Which cluster each node falls in, when it falls in exactly one.
    let mut cluster_of: Vec<Option<u32>> = (0..(2 * n - 1)).map(|_| None).collect();
    for i in 0..n {
        cluster_of[i] = Some(labels[i]);
    }
    let mut cases: Vec<u32> = model.kept.iter().map(|&p| model.points.weights[p]).collect();
    cases.resize(2 * n - 1, 0);
    for (t, merge) in merges.iter().enumerate() {
        let (l, r) = (merge.left as usize, merge.right as usize);
        cluster_of[n + t] = if cluster_of[l] == cluster_of[r] { cluster_of[l] } else { None };
        cases[n + t] = merge.size;
    }

    let mut nodes: Vec<Node> = Vec::new();
    let leaf = |id: usize, nodes: &mut Vec<Node>| {
        nodes.push(Node {
            id: id as u32,
            left: None,
            right: None,
            height: if id >= n { merges[id - n].height as f64 } else { 0.0 },
            cases: cases[id],
            cluster: cluster_of[id],
        });
    };
    for t in first..merges.len() {
        let merge = merges[t];
        for child in [merge.left as usize, merge.right as usize] {
            if child < n || child - n < first {
                leaf(child, &mut nodes);
            }
        }
        nodes.push(Node {
            id: (n + t) as u32,
            left: Some(merge.left),
            right: Some(merge.right),
            height: merge.height as f64,
            cases: merge.size,
            cluster: cluster_of[n + t],
        });
    }

    // The cut sits between the last merge applied and the first one that is
    // not: anywhere in that gap gives the same k, and the middle is the
    // honest place to draw it.
    let applied = n.saturating_sub(k);
    let below = if applied > 0 { merges[applied - 1].height as f64 } else { 0.0 };
    let above = merges.get(applied).map(|m| m.height as f64).unwrap_or(below);
    Dendrogram {
        root: Some((n + merges.len() - 1) as u32),
        cut_height: (below + above) / 2.0,
        truncated: first > 0,
        nodes,
    }
}

/// Profiles, distances, tree and cut in one call.
pub fn cluster(traces: &[Trace], names: &[String], resources: &[String], options: &Options) -> Clustering {
    let model = build(traces, options);
    finish(&model, traces, names, resources, options)
}
