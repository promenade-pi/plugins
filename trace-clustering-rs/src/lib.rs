//! The wasm boundary for `run.promenade.trace-clustering`.
//!
//! One kernel on the host's `scan-finalize/1` ABI, split where the cost is:
//!
//! - the **scan** keeps the traces, because every perspective is a different
//!   reading of the same event stream and none of them is known until the
//!   parameters arrive;
//! - **finalize** builds the profiles, the distances and the merge tree — and
//!   then caches all three, keyed by the parameters they actually depend on.
//!
//! That second cache is the point. The number of clusters is the one parameter
//! nobody can set in advance, and it is the only one the merge tree does not
//! depend on: with the tree held here, dragging it re-cuts a finished tree
//! instead of rebuilding one. Changing a perspective, the metric or the
//! linkage does rebuild, and does so without touching the database.

use serde::Deserialize;
use trace_clustering_core::distance::Metric;
use trace_clustering_core::linkage::Linkage;
use trace_clustering_core::profiles::{Perspective, Trace, NO_RESOURCE};
use trace_clustering_core::{build, finish, Clustering, Model, Options};
use wasm_bindgen::prelude::*;

/// Every ordered pair of activities can become a transition dimension, so the
/// profile — not the clustering — grows with the square of this.
const MAX_ACTIVITIES: usize = 256;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Params {
    clusters: Option<usize>,
    metric: Option<String>,
    linkage: Option<String>,
    activity_profile: Option<bool>,
    transition_profile: Option<bool>,
    performance_profile: Option<bool>,
    resource_profile: Option<bool>,
    max_points: Option<usize>,
    max_clusters: Option<usize>,
}

impl Params {
    fn options(&self) -> Options {
        let defaults = Options::default();
        let mut perspectives = Vec::new();
        if self.activity_profile.unwrap_or(true) {
            perspectives.push(Perspective::Activity);
        }
        if self.transition_profile.unwrap_or(true) {
            perspectives.push(Perspective::Transition);
        }
        if self.performance_profile.unwrap_or(false) {
            perspectives.push(Perspective::Performance);
        }
        if self.resource_profile.unwrap_or(false) {
            perspectives.push(Perspective::Resource);
        }
        // Every perspective switched off is not a question anyone meant to
        // ask: it makes every case the same point, and one cluster the only
        // possible answer. The activity profile is the one to fall back on,
        // being the one every log can supply.
        if perspectives.is_empty() {
            perspectives.push(Perspective::Activity);
        }
        Options {
            perspectives,
            metric: self.metric.as_deref().and_then(Metric::parse).unwrap_or(defaults.metric),
            linkage: self.linkage.as_deref().and_then(Linkage::parse).unwrap_or(defaults.linkage),
            clusters: self.clusters.unwrap_or(defaults.clusters).min(50),
            max_points: self.max_points.unwrap_or(defaults.max_points).clamp(2, 6_000),
            max_k: self.max_clusters.unwrap_or(defaults.max_k).clamp(2, 50),
            dendrogram: defaults.dendrogram,
        }
    }
}

/// What the cached model depends on. The number of clusters is deliberately
/// absent: it is the whole reason the model is cached.
fn model_key(options: &Options) -> String {
    format!(
        "{}|{}|{}|{}|{}",
        options.perspectives.iter().map(|p| p.id()).collect::<Vec<_>>().join(","),
        options.metric.id(),
        options.linkage.id(),
        options.max_points,
        options.max_k,
    )
}

/// `run.promenade.trace-clustering.cluster`: `TraditionalEventLog` -> `TraceClustering`.
#[wasm_bindgen]
pub struct ClusterScan {
    traces: Vec<Trace>,
    names: Vec<String>,
    resources: Vec<String>,
    n: usize,
    rows: u32,
    current_case: i32,
    started: bool,
    cached: Option<(String, Model)>,
}

#[wasm_bindgen]
impl ClusterScan {
    #[wasm_bindgen(constructor)]
    pub fn new(activities: usize) -> ClusterScan {
        ClusterScan {
            traces: Vec::new(),
            names: Vec::new(),
            resources: Vec::new(),
            n: activities.min(MAX_ACTIVITIES),
            rows: 0,
            current_case: 0,
            started: false,
            cached: None,
        }
    }

    #[wasm_bindgen(js_name = setActivityNames)]
    pub fn set_activity_names(&mut self, names: Vec<String>) {
        self.names = names;
        self.names.truncate(self.n);
    }

    #[wasm_bindgen(js_name = setResourceNames)]
    pub fn set_resource_names(&mut self, names: Vec<String>) {
        self.resources = names;
    }

    /// Ordered by (case, timestamp). `timestamps` is epoch-ms, `-1` for none.
    #[wasm_bindgen(js_name = pushChunk)]
    pub fn push_chunk(&mut self, cases: &[i32], activities: &[i32], timestamps: &[f64], resources: &[i32]) {
        let len = cases.len().min(activities.len());
        for i in 0..len {
            let case = cases[i];
            if !self.started || case != self.current_case {
                self.current_case = case;
                self.started = true;
                self.traces.push(Trace {
                    case,
                    activities: Vec::new(),
                    resources: Vec::new(),
                    start_ms: f64::NAN,
                    end_ms: f64::NAN,
                });
            }
            let activity = activities[i];
            if activity < 0 || activity as usize >= self.n {
                continue;
            }
            let trace = self.traces.last_mut().expect("a case was started");
            trace.activities.push(activity as u32);
            let resource = resources.get(i).copied().unwrap_or(-1);
            trace.resources.push(if resource < 0 { NO_RESOURCE } else { resource as u32 });
            let ts = timestamps.get(i).copied().unwrap_or(-1.0);
            if ts >= 0.0 {
                if !trace.start_ms.is_finite() {
                    trace.start_ms = ts;
                }
                // The scan is ordered by time, but a log with ties or with
                // missing stamps can still deliver them out of order, and a
                // negative duration would be a case that ended before it began.
                trace.end_ms = if trace.end_ms.is_finite() { trace.end_ms.max(ts) } else { ts };
            }
        }
        self.rows += len as u32;
    }

    pub fn finish(&mut self) {
        // A case whose every event was dropped by the activity limit is still
        // a case, but it has no behaviour to cluster on and would otherwise
        // become one more point at the origin pulling a cluster towards it.
        self.traces.retain(|trace| !trace.activities.is_empty());
    }

    #[wasm_bindgen(js_name = rowCount)]
    pub fn row_count(&self) -> u32 {
        self.rows
    }

    #[wasm_bindgen(js_name = caseCount)]
    pub fn case_count(&self) -> u32 {
        self.traces.len() as u32
    }

    pub fn finalize(&mut self, params: JsValue) -> Result<JsValue, JsValue> {
        let p: Params = serde_wasm_bindgen::from_value(params)
            .map_err(|e| JsValue::from_str(&format!("bad params: {e}")))?;
        let options = p.options();
        let key = model_key(&options);
        if self.cached.as_ref().map(|(cached, _)| cached != &key).unwrap_or(true) {
            self.cached = Some((key, build(&self.traces, &options)));
        }
        let model = &self.cached.as_ref().expect("a model was just built").1;
        let clustering: Clustering = finish(model, &self.traces, &self.names, &self.resources, &options);
        serde_wasm_bindgen::to_value(&clustering).map_err(|e| JsValue::from_str(&e.to_string()))
    }
}
