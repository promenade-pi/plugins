//! The wasm boundary for `run.promenade.etm`.
//!
//! One kernel on the host's `scan-finalize/1` ABI. The split is the usual
//! one and unusually load-bearing here: the **scan** reduces the log to its
//! distinct variants, and **finalize** runs the whole genetic search over
//! them. A log's case count therefore stops mattering after the scan — a
//! generation costs one alignment per *variant*, not per case — which is the
//! difference between a search that finishes and one that does not.
//!
//! `finalize` is not cheap and is not marked `cheap`: changing a weight
//! re-runs the search. That is honest rather than unfortunate, because the
//! weights are what the search optimises; re-cutting a cached result the way
//! the clustering plugin does would mean answering a different question with
//! the old answer.

use etm_core::fitness::{Log, Weights};
use etm_core::{mine, Mined, Options};
use serde::Deserialize;
use wasm_bindgen::prelude::*;

/// Every pair of activities is a potential directly-follows edge in a
/// candidate, and every activity is a potential leaf: the search space grows
/// fast enough with the alphabet that a cap belongs here.
const MAX_ACTIVITIES: usize = 128;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Params {
    population: Option<usize>,
    generations: Option<usize>,
    elitism: Option<usize>,
    tournament: Option<usize>,
    crossover: Option<f64>,
    mutation: Option<f64>,
    tau: Option<f64>,
    weight_fitness: Option<f64>,
    weight_precision: Option<f64>,
    weight_generalization: Option<f64>,
    weight_simplicity: Option<f64>,
    seed: Option<u64>,
    max_nodes: Option<usize>,
    target: Option<f64>,
    variant_limit: Option<usize>,
}

impl Params {
    fn options(&self) -> Options {
        let defaults = Options::default();
        Options {
            population: self.population.unwrap_or(defaults.population).clamp(4, 500),
            generations: self.generations.unwrap_or(defaults.generations).clamp(1, 500),
            elitism: self.elitism.unwrap_or(defaults.elitism).clamp(1, 50),
            tournament: self.tournament.unwrap_or(defaults.tournament).clamp(2, 20),
            crossover: self.crossover.unwrap_or(defaults.crossover).clamp(0.0, 1.0),
            mutation: self.mutation.unwrap_or(defaults.mutation).clamp(0.0, 1.0),
            tau: self.tau.unwrap_or(defaults.tau).clamp(0.0, 0.9),
            weights: Weights {
                fitness: self.weight_fitness.unwrap_or(defaults.weights.fitness).max(0.0),
                precision: self.weight_precision.unwrap_or(defaults.weights.precision).max(0.0),
                generalization: self
                    .weight_generalization
                    .unwrap_or(defaults.weights.generalization)
                    .max(0.0),
                simplicity: self.weight_simplicity.unwrap_or(defaults.weights.simplicity).max(0.0),
            },
            seed: self.seed.unwrap_or(defaults.seed),
            max_nodes: self.max_nodes.unwrap_or(defaults.max_nodes).clamp(3, 400),
            target: self.target.unwrap_or(defaults.target).clamp(0.0, 1.0),
        }
    }
}

/// `run.promenade.etm.discover`: `TraditionalEventLog` -> `ProcessTree`.
#[wasm_bindgen]
pub struct EtmScan {
    /// Distinct traces and how many cases each stands for, accumulated as the
    /// stream arrives.
    variants: Vec<(Vec<u32>, u32)>,
    index: std::collections::HashMap<Vec<u32>, usize>,
    current: Vec<u32>,
    names: Vec<String>,
    n: usize,
    rows: u32,
    cases: u32,
    current_case: i32,
    started: bool,
}

#[wasm_bindgen]
impl EtmScan {
    #[wasm_bindgen(constructor)]
    pub fn new(activities: usize) -> EtmScan {
        EtmScan {
            variants: Vec::new(),
            index: std::collections::HashMap::new(),
            current: Vec::new(),
            names: Vec::new(),
            n: activities.min(MAX_ACTIVITIES),
            rows: 0,
            cases: 0,
            current_case: 0,
            started: false,
        }
    }

    #[wasm_bindgen(js_name = setActivityNames)]
    pub fn set_activity_names(&mut self, names: Vec<String>) {
        self.names = names;
        self.names.truncate(self.n);
    }

    #[wasm_bindgen(js_name = pushChunk)]
    pub fn push_chunk(&mut self, cases: &[i32], activities: &[i32]) {
        let len = cases.len().min(activities.len());
        for i in 0..len {
            let case = cases[i];
            if !self.started || case != self.current_case {
                self.close();
                self.current_case = case;
                self.started = true;
            }
            let activity = activities[i];
            if activity >= 0 && (activity as usize) < self.n {
                self.current.push(activity as u32);
            }
        }
        self.rows += len as u32;
    }

    fn close(&mut self) {
        if !self.started {
            return;
        }
        self.cases += 1;
        let trace = std::mem::take(&mut self.current);
        match self.index.get(&trace) {
            Some(&at) => self.variants[at].1 += 1,
            None => {
                self.index.insert(trace.clone(), self.variants.len());
                self.variants.push((trace, 1));
            }
        }
    }

    pub fn finish(&mut self) {
        self.close();
        self.started = false;
    }

    #[wasm_bindgen(js_name = rowCount)]
    pub fn row_count(&self) -> u32 {
        self.rows
    }

    #[wasm_bindgen(js_name = caseCount)]
    pub fn case_count(&self) -> u32 {
        self.cases
    }

    pub fn finalize(&self, params: JsValue) -> Result<JsValue, JsValue> {
        let p: Params = serde_wasm_bindgen::from_value(params)
            .map_err(|e| JsValue::from_str(&format!("bad params: {e}")))?;

        // The most frequent variants, when a log has more than the search can
        // afford. Every generation aligns against all of them, so this is the
        // one number that decides whether a run takes seconds or minutes —
        // and the rare variants it drops are the ones a model should not be
        // shaped by anyway. What was dropped is reported, never hidden.
        let limit = p.variant_limit.unwrap_or(200).clamp(1, 5_000);
        let mut variants = self.variants.clone();
        variants.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
        let dropped = variants.len().saturating_sub(limit);
        let dropped_cases: u32 = variants.iter().skip(limit).map(|(_, count)| count).sum();
        variants.truncate(limit);

        let log = Log { variants, activities: self.names.clone() };
        let result: Mined = mine(&log, &p.options(), &mut |_| true);

        let payload = Payload {
            root: result.tree.root,
            nodes: result.tree.nodes,
            activities: result.tree.activities,
            score: result.score,
            history: result.history,
            stats: OutStats {
                generations: result.stats.generations,
                population: result.stats.population,
                evaluated: result.stats.evaluated,
                cached: result.stats.cached,
                unscorable: result.stats.unscorable,
                variants: result.stats.variants,
                total_variants: self.variants.len(),
                dropped_variants: dropped,
                dropped_cases,
                cases: self.cases,
                activities: result.stats.activities,
                nodes: result.stats.nodes,
                leaves: result.stats.leaves,
                silent: result.stats.silent,
                converged: result.stats.converged,
                fitness: result.score.fitness,
                precision: result.score.precision,
                generalization: result.score.generalization,
                simplicity: result.score.simplicity,
                overall: result.score.overall,
            },
        };
        serde_wasm_bindgen::to_value(&payload).map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

/// What the host stores.
///
/// The tree's own three fields sit at the top level because `ProcessTree` is
/// a shared artifact type: the process-tree viewer reads exactly `root`,
/// `nodes` and `activities`, and a miner that nested them inside a wrapper of
/// its own would need a viewer of its own for no reason.
///
/// Written out field by field rather than with `#[serde(flatten)]`:
/// `serde-wasm-bindgen` renders a flattened struct as a JS `Map`, which the
/// host spreads into nothing and reports no error about — the same trap the
/// tree generator's own payload documents.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Payload {
    root: u32,
    nodes: Vec<etm_core::TreeNode>,
    activities: Vec<String>,
    score: etm_core::Dimensions,
    history: Vec<etm_core::Generation>,
    stats: OutStats,
}

/// The run's own facts, as one flat object the host copies into `meta`.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct OutStats {
    generations: usize,
    population: usize,
    evaluated: usize,
    cached: usize,
    unscorable: usize,
    variants: usize,
    total_variants: usize,
    dropped_variants: usize,
    dropped_cases: u32,
    cases: u32,
    activities: usize,
    nodes: usize,
    leaves: usize,
    silent: usize,
    converged: bool,
    fitness: f64,
    precision: f64,
    generalization: f64,
    simplicity: f64,
    overall: f64,
}
