//! Conformance checking — replays a log against a Petri net, two ways.
//!
//! Both techniques answer "does this model explain this log", and both are
//! here rather than in two packages because they share everything that
//! matters: the same two inputs, the same one-pass scan into per-case
//! sequences, the same variant grouping, the same resolved model. What
//! differs is one loop body.
//!
//! # Alignments
//!
//! Given a trace and a model, an *alignment* is the cheapest way to explain
//! the trace in terms of the model: a sequence of moves that is simultaneously
//! a valid firing sequence of the net and, once its log-side is read off,
//! the trace itself. Three move kinds:
//!
//!   sync move   the next trace activity IS the label of a transition that is
//!               enabled right now — both advance together. Cost 0.
//!   log move    the next trace activity has no matching enabled transition —
//!               it is skipped, unexplained by the model. Cost 1.
//!   model move  a transition fires without a matching trace activity — the
//!               model needed a step the log does not show. Cost 1, or 0 if
//!               the transition is silent (unlabelled): a silent step is by
//!               definition never observed in a log, so it costs nothing to
//!               assume it happened.
//!
//! The search space is the *synchronous product*: states are (marking, how
//! much of the trace has been consumed). This is exactly Dijkstra's shortest
//! path from (initial marking, 0) to (final marking, |trace|) — not the
//! ILP-heuristic-accelerated A* the ProM/pm4py reference implementations use
//! (that needs a marking-equation LP solver, real additional machinery), but
//! it finds the same *optimal* alignment: Dijkstra with zero-weight edges
//! (every sync and silent move) is still exact, just potentially slower on
//! very large search spaces. See `docs/algorithm.md`.
//!
//! Alignment runs once per *distinct trace variant*, not once per case — on
//! a real log, hundreds of thousands of cases are typically only a few
//! hundred distinct activity sequences (see the Cases & Variants view), so
//! this is the difference between a search that finishes instantly and one
//! that redoes the same work hundreds of thousands of times.
//!
//! # Token-based replay
//!
//! The older, cheaper technique (Rozinat & van der Aalst 2008): fire the
//! trace through the net event by event, and when a transition is not
//! enabled, *force* it — put the tokens it needs into the empty input places
//! and count them as **missing**. Tokens still sitting in the net when the
//! trace ends are **remaining**. Fitness is how few of each there were,
//! against how many tokens the replay produced and consumed in total.
//!
//! It is a linear walk, not a search: no state space, no cap, no way to
//! hang. The price is that it is *optimistic* — it commits to a choice at
//! every step and never backtracks, so on a model with duplicate labels or
//! heavy concurrency it can report a better fitness than an alignment would.
//! What it gives back is a diagnosis an alignment does not: the deviation is
//! attributed to a *place*, not to a position in a move sequence, so the
//! answer to "where in the model does this log break" is a coordinate on the
//! net rather than something to be read off a table.
//!
//! Silent transitions are not force-fired. Before declaring a transition
//! un-enabled, a bounded breadth-first search fires *only* silent
//! transitions looking for a marking that enables it — without this, every
//! Inductive Miner model (which is mostly silent routing) would replay as
//! near-total deviation. The same search runs once more at the end, to reach
//! the final marking before counting what is left over.

use alignment_core::*;
use wasm_bindgen::prelude::*;

/// Reads the model out of `params` — the one thing both kernels need before
/// they can do anything, and the one thing the generic ABI has no slot for.
fn model_from(params: JsValue) -> Result<(Model, Params), JsValue> {
    let p: Params = serde_wasm_bindgen::from_value(params)
        .map_err(|e| JsValue::from_str(&format!("bad params: {e}")))?;
    let model_in = p.model.as_ref().ok_or_else(|| JsValue::from_str("no model selected"))?;
    let model = Model::build(model_in).map_err(|e| JsValue::from_str(&e))?;
    Ok((model, p))
}

/// The host's WASM kernel ABI:
///
///   new Kernel(nActivities)
///   .pushChunk(Int32Array cases, Int32Array activities)
///   .finish()
///   .finalize(params) -> result
///   .free()
///
/// Unlike every other plugin here, `params` carries the *model* as well as
/// the usual small UI values — conformance checking is inherently a two-input
/// action (log + model), and the generic ABI has only one data channel into
/// the kernel besides the scanned log. The host resolves the model's
/// transition labels into the log's own activity id space before sending it,
/// so nothing in this file ever sees an activity name.
#[wasm_bindgen]
pub struct AlignmentScan { inner: TraceScan }

#[wasm_bindgen]
impl AlignmentScan {
    #[wasm_bindgen(constructor)]
    pub fn new(n_activities: usize) -> AlignmentScan {
        AlignmentScan { inner: TraceScan::new(n_activities) }
    }

    #[wasm_bindgen(js_name = pushChunk)]
    pub fn push_chunk(&mut self, cases: &[i32], activities: &[i32]) {
        self.inner.push_chunk(cases, activities);
    }

    pub fn finish(&mut self) { self.inner.finish(); }

    #[wasm_bindgen(js_name = rowCount)]
    pub fn row_count(&self) -> u32 { self.inner.rows }

    #[wasm_bindgen(js_name = caseCount)]
    pub fn case_count(&self) -> u32 { self.inner.cases }

    /// The cheap stage: group into variants, align each once.
    #[wasm_bindgen(js_name = finalize)]
    pub fn finalize(&self, params: JsValue) -> Result<JsValue, JsValue> {
        let (model, p) = model_from(params)?;
        let limit = p.variant_limit.unwrap_or(1000).max(1) as usize;
        serde_wasm_bindgen::to_value(&self.inner.align(&model, limit))
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

/// Token-based replay over the same scan. See the module header for what it
/// does differently and why it is worth having beside the alignment.
#[wasm_bindgen]
pub struct TokenReplayScan { inner: TraceScan }

#[wasm_bindgen]
impl TokenReplayScan {
    #[wasm_bindgen(constructor)]
    pub fn new(n_activities: usize) -> TokenReplayScan {
        TokenReplayScan { inner: TraceScan::new(n_activities) }
    }

    #[wasm_bindgen(js_name = pushChunk)]
    pub fn push_chunk(&mut self, cases: &[i32], activities: &[i32]) {
        self.inner.push_chunk(cases, activities);
    }

    pub fn finish(&mut self) { self.inner.finish(); }

    #[wasm_bindgen(js_name = rowCount)]
    pub fn row_count(&self) -> u32 { self.inner.rows }

    #[wasm_bindgen(js_name = caseCount)]
    pub fn case_count(&self) -> u32 { self.inner.cases }

    #[wasm_bindgen(js_name = finalize)]
    pub fn finalize(&self, params: JsValue) -> Result<JsValue, JsValue> {
        let (model, p) = model_from(params)?;
        let limit = p.variant_limit.unwrap_or(5000).max(1) as usize;
        serde_wasm_bindgen::to_value(&self.inner.token_replay(&model, limit))
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }
}
