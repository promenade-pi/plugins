//! The four quality dimensions, and the one number the search climbs.
//!
//! > Buijs, J.C.A.M., van Dongen, B.F. & van der Aalst, W.M.P. (2012).
//! > *A genetic algorithm for discovering process trees.* IEEE CEC.
//!
//! The paper's central claim is not the genetic algorithm — it is that
//! discovery has **four** objectives, that they trade against each other, and
//! that a miner should let you say which ones you care about instead of
//! hard-coding one answer. A model can replay every trace and allow every
//! other trace too (perfect fitness, no precision); it can allow exactly the
//! traces in the log and nothing else (perfect precision, no generalization).
//! Every other miner in this workspace picks a point on that trade-off for
//! you. This one takes the weights as parameters, which is the whole reason
//! it is worth having alongside them.
//!
//! Three of the four are read off an alignment, so they come from one pass
//! over the log per candidate: `alignment-core` is doing the work, and this
//! module is the accounting.

use crate::net::Candidate;
use alignment_core::{enabled_visible, shortest_alignment};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use tree_gen_core::tree::Node;

/// How much each dimension counts. Normalised before use, so only the ratios
/// matter.
#[derive(Clone, Copy, Debug)]
pub struct Weights {
    pub fitness: f64,
    pub precision: f64,
    pub generalization: f64,
    pub simplicity: f64,
}

impl Default for Weights {
    fn default() -> Self {
        // The paper's own emphasis: a model that cannot replay the log is not
        // a candidate at all, whatever else it scores, so replay fitness is
        // weighted an order of magnitude above the rest.
        Self { fitness: 10.0, precision: 1.0, generalization: 1.0, simplicity: 1.0 }
    }
}

impl Weights {
    pub fn overall(&self, score: &Dimensions) -> f64 {
        let total = self.fitness + self.precision + self.generalization + self.simplicity;
        if total <= 0.0 {
            return 0.0;
        }
        (self.fitness * score.fitness
            + self.precision * score.precision
            + self.generalization * score.generalization
            + self.simplicity * score.simplicity)
            / total
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dimensions {
    /// How much of the log the model can replay, by alignment cost.
    pub fitness: f64,
    /// How little behaviour the model allows that the log never shows.
    pub precision: f64,
    /// How well-supported each part of the model is by repeated use.
    pub generalization: f64,
    /// How small the model is for what it has to express.
    pub simplicity: f64,
    /// The weighted combination the search actually climbs.
    pub overall: f64,
}

/// A log, as the search sees it: distinct traces and how many cases each
/// stands for. Scoring runs per *variant*, which is what makes a real log's
/// case count irrelevant to the cost of a generation.
pub struct Log {
    pub variants: Vec<(Vec<u32>, u32)>,
    pub activities: Vec<String>,
}

impl Log {
    pub fn cases(&self) -> u32 {
        self.variants.iter().map(|(_, count)| count).sum()
    }

    pub fn ids(&self) -> HashMap<String, u32> {
        self.activities.iter().enumerate().map(|(i, name)| (name.clone(), i as u32)).collect()
    }
}

/// The three dimensions that need the log, in one pass over the variants.
///
/// Fitness and precision are computed exactly as the conformance-checking
/// plugin computes them — same alignment, same escaping-edges definition —
/// because a miner that optimises a different number from the one the
/// workspace later reports would be optimising the wrong thing.
fn replay(candidate: &Candidate, log: &Log) -> (f64, f64, HashMap<u32, u32>) {
    let model = &candidate.model;
    let model_only = shortest_alignment(model, &[]);
    let model_only_cost = if model_only.reached { model_only.cost } else { 0 };

    let mut weighted_fitness = 0f64;
    let mut cases_aligned = 0u32;
    let mut used_at: HashMap<u128, HashSet<u32>> = HashMap::new();
    let mut executions: HashMap<u32, u32> = HashMap::new();

    for (trace, count) in &log.variants {
        let result = shortest_alignment(model, trace);
        if !result.reached {
            // A trace the model cannot reach its final marking for scores
            // zero rather than being skipped: "my model explains nothing"
            // must not read as "there was nothing to explain".
            continue;
        }
        let worst = trace.len() as u32 + model_only_cost;
        let fitness = if worst == 0 { 1.0 } else { 1.0 - (result.cost as f64 / worst as f64) };
        weighted_fitness += fitness * *count as f64;
        cases_aligned += count;

        let mut marking = model.initial;
        for step in &result.moves {
            if step.kind == "sync" {
                let activity = step.activity.expect("a sync move carries its activity");
                used_at.entry(marking).or_default().insert(activity);
                *executions.entry(activity).or_default() += count;
            }
            marking = step.after;
        }
    }

    let cases = log.cases();
    let fitness = if cases == 0 { 1.0 } else { weighted_fitness / cases as f64 };

    let mut used = 0usize;
    let mut enabled = 0usize;
    for (marking, activities) in &used_at {
        used += activities.len();
        enabled += enabled_visible(model, *marking).len();
    }
    let precision = if enabled == 0 { 0.0 } else { used as f64 / enabled as f64 };

    let _ = cases_aligned;
    (fitness, precision, executions)
}

/// How well each part of the model is supported by use.
///
/// Buijs' form: a node seen once is barely evidence, a node seen a hundred
/// times is; the penalty therefore falls off as `1/sqrt(executions)`. A leaf
/// the log never executes is the worst case and scores zero — which is how a
/// tree full of activities the log does not contain is punished twice, here
/// and in simplicity.
fn generalization(candidate: &Candidate, executions: &HashMap<u32, u32>) -> f64 {
    if candidate.leaf_activities.is_empty() {
        // A tree of nothing but silent steps generalises to everything and
        // explains nothing; it is not "perfectly general".
        return 0.0;
    }
    let penalty: f64 = candidate
        .leaf_activities
        .iter()
        .map(|activity| match executions.get(activity) {
            None | Some(0) => 1.0,
            Some(n) => 1.0 / (*n as f64).sqrt(),
        })
        .sum();
    1.0 - penalty / candidate.leaf_activities.len() as f64
}

/// How small the model is for what it has to say.
///
/// Counted against two things the log fixes: an activity that appears more
/// than once in the tree is a duplicate, and an activity in the log that
/// appears nowhere in the tree is missing. Both are real costs to a reader,
/// and both are things a genetic search will happily produce if nothing
/// charges for them — a tree can always improve its fitness by adding
/// another copy of an activity.
pub fn simplicity(tree: &Node, log: &Log) -> f64 {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    fn walk<'a>(node: &'a Node, seen: &mut HashMap<&'a str, usize>) {
        match node {
            Node::Activity(name) => *seen.entry(name.as_str()).or_default() += 1,
            Node::Tau => {}
            Node::Op(_, children) => children.iter().for_each(|c| walk(c, seen)),
        }
    }
    walk(tree, &mut seen);

    let leaves: usize = seen.values().sum();
    let duplicates: usize = seen.values().map(|count| count - 1).sum();
    let missing = log.activities.iter().filter(|name| !seen.contains_key(name.as_str())).count();
    let denominator = leaves + log.activities.len();
    if denominator == 0 {
        return 1.0;
    }
    1.0 - (duplicates + missing) as f64 / denominator as f64
}

/// Every dimension of one candidate, plus the weighted total.
pub fn score(tree: &Node, candidate: &Candidate, log: &Log, weights: &Weights) -> Dimensions {
    let (fitness, precision, executions) = replay(candidate, log);
    let mut dimensions = Dimensions {
        fitness: fitness.clamp(0.0, 1.0),
        precision: precision.clamp(0.0, 1.0),
        generalization: generalization(candidate, &executions).clamp(0.0, 1.0),
        simplicity: simplicity(tree, log).clamp(0.0, 1.0),
        overall: 0.0,
    };
    dimensions.overall = weights.overall(&dimensions);
    dimensions
}

/// What an unscorable candidate gets: nothing, in every dimension.
pub fn zero() -> Dimensions {
    Dimensions::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::to_candidate;
    use tree_gen_core::tree::Operator;

    fn log(variants: &[(&[u32], u32)], activities: &[&str]) -> Log {
        Log {
            variants: variants.iter().map(|(t, c)| (t.to_vec(), *c)).collect(),
            activities: activities.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn scored(tree: &Node, log: &Log) -> Dimensions {
        let candidate = to_candidate(tree, &log.ids(), log.activities.len()).expect("convertible");
        score(tree, &candidate, log, &Weights::default())
    }

    #[test]
    fn the_model_that_is_the_log_replays_it_perfectly() {
        let l = log(&[(&[0, 1], 5)], &["a", "b"]);
        let tree = Node::Op(
            Operator::Sequence,
            vec![Node::Activity("a".into()), Node::Activity("b".into())],
        );
        let d = scored(&tree, &l);
        assert!((d.fitness - 1.0).abs() < 1e-9, "fitness {}", d.fitness);
        assert!((d.precision - 1.0).abs() < 1e-9, "precision {}", d.precision);
        assert!((d.simplicity - 1.0).abs() < 1e-9, "simplicity {}", d.simplicity);
    }

    #[test]
    fn a_model_allowing_what_the_log_never_does_loses_precision_not_fitness() {
        // The log only ever does "a"; the model also offers "b".
        let l = log(&[(&[0], 10)], &["a", "b"]);
        let loose = Node::Op(
            Operator::Xor,
            vec![Node::Activity("a".into()), Node::Activity("b".into())],
        );
        let d = scored(&loose, &l);
        assert!(d.fitness > 0.99, "it replays the log exactly: {}", d.fitness);
        // One marking is visited before a sync; from it the model enables two
        // activities and the log took one.
        assert!((d.precision - 0.5).abs() < 1e-9, "one escaping edge of two: {}", d.precision);
    }

    /// What escaping-edges precision can and cannot see.
    ///
    /// A loop around a choice over the whole alphabet allows *every* sequence
    /// of activities — and still scores precision 1.0 against a log that used
    /// every activity, because the loop returns to the same marking each time
    /// and at that one marking the log did take every enabled activity. The
    /// extra behaviour is in the order and the repetition, which a
    /// marking-indexed measure cannot distinguish.
    ///
    /// This is a property of the measure, not a defect here — it is why the
    /// paper weights four dimensions rather than trusting one, and why
    /// simplicity and generalization are what actually hold such a model back
    /// in the search.
    #[test]
    fn precision_cannot_see_a_flower_models_extra_orderings() {
        let l = log(&[(&[0, 1], 10)], &["a", "b"]);
        let flower = Node::Op(
            Operator::Loop,
            vec![
                Node::Op(Operator::Xor, vec![Node::Activity("a".into()), Node::Activity("b".into())]),
                Node::Tau,
            ],
        );
        let d = scored(&flower, &l);
        assert!((d.precision - 1.0).abs() < 1e-9, "{}", d.precision);
        assert!(d.fitness > 0.9);
    }

    #[test]
    fn a_duplicated_activity_and_a_missing_one_both_cost_simplicity() {
        let l = log(&[(&[0, 1], 1)], &["a", "b"]);
        let exact = Node::Op(
            Operator::Sequence,
            vec![Node::Activity("a".into()), Node::Activity("b".into())],
        );
        assert!((simplicity(&exact, &l) - 1.0).abs() < 1e-9);

        let duplicated = Node::Op(
            Operator::Sequence,
            vec![Node::Activity("a".into()), Node::Activity("b".into()), Node::Activity("a".into())],
        );
        assert!(simplicity(&duplicated, &l) < 1.0, "a second copy of “a” is not free");

        let missing = Node::Activity("a".into());
        assert!(simplicity(&missing, &l) < 1.0, "leaving “b” out is not free");
    }

    #[test]
    fn a_leaf_the_log_never_executes_drags_generalization_down() {
        let l = log(&[(&[0], 50)], &["a"]);
        let only_a = Node::Activity("a".into());
        let well_supported = scored(&only_a, &l);

        // "a" 50 times is strong evidence; a never-used branch is none.
        let with_unused = Node::Op(
            Operator::Sequence,
            vec![Node::Activity("a".into()), Node::Activity("ghost".into())],
        );
        let with_ghost = scored(&with_unused, &l);
        assert!(
            with_ghost.generalization < well_supported.generalization,
            "{} should be below {}", with_ghost.generalization, well_supported.generalization
        );
    }

    #[test]
    fn the_weights_decide_which_model_wins() {
        // A log that only does "a", and two models of it: the exact one, and
        // one that also offers a "b" the log never shows. The second replays
        // the log just as well and allows more, so which is "better" is
        // exactly the question the weights answer.
        let l = log(&[(&[0], 10)], &["a", "b"]);
        let exact = Node::Activity("a".into());
        let loose = Node::Op(
            Operator::Xor,
            vec![Node::Activity("a".into()), Node::Activity("b".into())],
        );
        let c_exact = to_candidate(&exact, &l.ids(), 2).unwrap();
        let c_loose = to_candidate(&loose, &l.ids(), 2).unwrap();

        let precision_first = Weights { fitness: 1.0, precision: 10.0, generalization: 0.0, simplicity: 0.0 };
        assert!(
            score(&exact, &c_exact, &l, &precision_first).overall
                > score(&loose, &c_loose, &l, &precision_first).overall,
            "weighting precision must prefer the model that allows less"
        );

        // Simplicity pulls the other way here: the looser model mentions
        // every activity in the log, and the exact one leaves "b" out.
        let simplicity_first = Weights { fitness: 1.0, precision: 0.0, generalization: 0.0, simplicity: 10.0 };
        assert!(
            score(&loose, &c_loose, &l, &simplicity_first).overall
                > score(&exact, &c_exact, &l, &simplicity_first).overall,
            "weighting simplicity must prefer the model that leaves nothing out"
        );
    }
}
