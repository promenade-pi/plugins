//! The Evolutionary Tree Miner: discovery as a search rather than a
//! construction.
//!
//! > Buijs, J.C.A.M., van Dongen, B.F. & van der Aalst, W.M.P. (2012).
//! > *A genetic algorithm for discovering process trees.* IEEE CEC, 1–8.
//!
//! Every other miner in this workspace builds a model out of the log by a
//! fixed recipe: count the directly-follows pairs, cut them a particular
//! way, emit the result. Each recipe implies one answer to the question of
//! what a *good* model is, and none of them lets you disagree.
//!
//! This one searches instead. It keeps a population of candidate process
//! trees, scores each against the log on four dimensions — replay fitness,
//! precision, generalization, simplicity — and breeds the survivors. The
//! weights are yours. That is the whole point: a model that replays
//! everything and forbids nothing, and a model that allows exactly the log
//! and nothing more, are both *correct* answers to badly-posed questions,
//! and which one you want depends on what you are doing with it.
//!
//! The cost is honesty about what it is: a stochastic search with no
//! guarantee of finding the best tree, only of never losing the best one it
//! has found. Runs are reproducible from the seed, and every generation's
//! score is reported so that a run which converged early and a run which was
//! cut off mid-climb can be told apart.
//!
//! Built out of four other plugins' crates and no new mathematics:
//! `tree-gen-core` for the tree and its random generation, `bpmn-core` to
//! turn a candidate into a Petri net, `alignment-core` to score it, and —
//! in the invariants — `soundness-core` and `playout-core` to check that
//! what comes out is sound and that a model which *is* the log scores one.

pub mod fitness;
pub mod genetic;
pub mod net;

pub use fitness::{Dimensions, Log, Weights};
/// Re-exported so the kernel depends on this crate alone: which crate the
/// tree type came from is an implementation detail of the search, not part
/// of its contract.
pub use tree_gen_core::tree::TreeNode;

use net::Unscorable;
use serde::Serialize;
use std::collections::HashMap;
use tree_gen_core::rng::Rng;
use tree_gen_core::tree::{to_payload, Node, ProcessTreePayload};

#[derive(Clone, Debug)]
pub struct Options {
    pub population: usize,
    pub generations: usize,
    /// How many of the best survive a generation untouched. At least 1, or
    /// the search can lose the best model it has found.
    pub elitism: usize,
    pub tournament: usize,
    /// Probability that a child comes from two parents rather than one.
    pub crossover: f64,
    /// Probability that a child is then mutated.
    pub mutation: f64,
    /// Probability that a new leaf is silent rather than an activity.
    pub tau: f64,
    pub weights: Weights,
    pub seed: u64,
    /// Candidates above this many nodes are not scored. Bloat control: a
    /// genetic search will grow trees forever if nothing charges for size.
    pub max_nodes: usize,
    /// Stop as soon as the best overall score reaches this.
    pub target: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            population: 40,
            generations: 30,
            elitism: 2,
            tournament: 3,
            crossover: 0.7,
            mutation: 0.4,
            tau: 0.15,
            weights: Weights::default(),
            seed: 42,
            max_nodes: 120,
            target: 1.0,
        }
    }
}

/// One generation's result, for the history a reader needs to tell a
/// converged run from a truncated one.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Generation {
    pub generation: usize,
    pub best: f64,
    pub mean: f64,
    /// Candidates too large, or that produced no net, this generation.
    pub unscorable: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub generations: usize,
    pub population: usize,
    pub evaluated: usize,
    /// Scores served from the cache instead of recomputed — the reason a run
    /// of 40 × 30 does not cost 1200 alignments per variant.
    pub cached: usize,
    pub unscorable: usize,
    pub variants: usize,
    pub cases: u32,
    pub activities: usize,
    pub nodes: usize,
    pub leaves: usize,
    pub silent: usize,
    /// True when the target score was reached and the search stopped early.
    pub converged: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mined {
    pub tree: ProcessTreePayload,
    pub score: Dimensions,
    pub history: Vec<Generation>,
    pub stats: Stats,
}

/// A tree's identity for the score cache: its printed form.
///
/// Populations are full of duplicates — elitism copies the best individual
/// forward unchanged every generation, and crossover between similar parents
/// often reproduces one of them — and scoring is the only expensive thing
/// here. Keying on the shape rather than on a hash of it keeps the cache
/// exact, at the cost of a string per distinct candidate.
fn key(node: &Node) -> String {
    match node {
        Node::Activity(name) => format!("'{name}"),
        Node::Tau => "τ".to_string(),
        Node::Op(op, children) => {
            let inner: Vec<String> = children.iter().map(key).collect();
            format!("{}({})", op.wire(), inner.join(","))
        }
    }
}

/// Runs the search.
///
/// `progress` is called once per generation with the generation's summary,
/// so a host can report a run that takes minutes. It is also the cancel
/// point: returning `false` stops the search and returns the best tree found
/// so far, which is always a usable model rather than nothing.
pub fn mine(log: &Log, options: &Options, progress: &mut dyn FnMut(&Generation) -> bool) -> Mined {
    let mut rng = Rng::new(options.seed);
    let ids = log.ids();
    let alphabet = log.activities.len();
    let population_size = options.population.max(2);

    let mut population = genetic::seed_population(&mut rng, &log.activities, population_size, options.tau);
    let mut cache: HashMap<String, Dimensions> = HashMap::new();
    let mut history = Vec::new();
    let mut stats = Stats {
        population: population_size,
        variants: log.variants.len(),
        cases: log.cases(),
        activities: alphabet,
        ..Stats::default()
    };

    let mut best = (population[0].clone(), fitness::zero());

    for generation in 0..options.generations.max(1) {
        let mut scores = Vec::with_capacity(population.len());
        let mut unscorable = 0usize;

        for tree in &population {
            let id = key(tree);
            if let Some(hit) = cache.get(&id) {
                stats.cached += 1;
                scores.push(*hit);
                continue;
            }
            let dimensions = if genetic::size(tree) > options.max_nodes {
                unscorable += 1;
                fitness::zero()
            } else {
                match net::to_candidate(tree, &ids, alphabet) {
                    Ok(candidate) => {
                        stats.evaluated += 1;
                        fitness::score(tree, &candidate, log, &options.weights)
                    }
                    Err(Unscorable::NoNet(_)) | Err(Unscorable::TooLarge(_)) => {
                        unscorable += 1;
                        fitness::zero()
                    }
                }
            };
            cache.insert(id, dimensions);
            scores.push(dimensions);
        }
        stats.unscorable += unscorable;

        let overall: Vec<f64> = scores.iter().map(|s| s.overall).collect();
        let (top, top_score) = overall
            .iter()
            .enumerate()
            .max_by(|l, r| l.1.partial_cmp(r.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, s)| (i, *s))
            .unwrap_or((0, 0.0));
        if top_score > best.1.overall {
            best = (population[top].clone(), scores[top]);
        }

        let summary = Generation {
            generation,
            best: best.1.overall,
            mean: overall.iter().sum::<f64>() / overall.len() as f64,
            unscorable,
        };
        history.push(summary);
        stats.generations = generation + 1;

        if best.1.overall >= options.target {
            stats.converged = true;
            break;
        }
        if !progress(&summary) {
            break;
        }
        if generation + 1 == options.generations.max(1) {
            break;
        }

        // The next generation: the elite carried over unchanged, the rest
        // bred from tournament winners.
        let mut ranked: Vec<usize> = (0..population.len()).collect();
        ranked.sort_by(|l, r| {
            overall[*r].partial_cmp(&overall[*l]).unwrap_or(std::cmp::Ordering::Equal).then(l.cmp(r))
        });
        let mut next: Vec<Node> = ranked
            .iter()
            .take(options.elitism.clamp(1, population_size))
            .map(|&i| population[i].clone())
            .collect();

        while next.len() < population_size {
            let parent = genetic::tournament(&mut rng, &overall, options.tournament);
            let mut child = if rng.unit() < options.crossover {
                let other = genetic::tournament(&mut rng, &overall, options.tournament);
                genetic::crossover(&mut rng, &population[parent], &population[other])
            } else {
                population[parent].clone()
            };
            if rng.unit() < options.mutation {
                child = genetic::mutate(&mut rng, &child, &log.activities, options.tau);
            }
            next.push(child);
        }
        population = next;
    }

    let tree = best.0;
    stats.nodes = genetic::size(&tree);
    stats.leaves = tree.count(|n| matches!(n, Node::Activity(_)));
    stats.silent = tree.count(|n| matches!(n, Node::Tau));

    Mined { tree: to_payload(&tree), score: best.1, history, stats }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(variants: &[(&[u32], u32)], activities: &[&str]) -> Log {
        Log {
            variants: variants.iter().map(|(t, c)| (t.to_vec(), *c)).collect(),
            activities: activities.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn run(log: &Log, options: Options) -> Mined {
        mine(log, &options, &mut |_| true)
    }

    #[test]
    fn a_log_of_one_sequence_is_discovered_exactly() {
        let l = log(&[(&[0, 1, 2], 20)], &["a", "b", "c"]);
        let mined = run(&l, Options { seed: 1, ..Options::default() });
        assert!(mined.score.fitness > 0.99, "fitness {}", mined.score.fitness);
        assert!(mined.score.overall > 0.9, "overall {}", mined.score.overall);
    }

    #[test]
    fn the_best_score_never_falls() {
        let l = log(&[(&[0, 1], 5), (&[1, 0], 5), (&[0, 1, 0], 2)], &["a", "b"]);
        let mined = run(&l, Options { seed: 9, generations: 15, ..Options::default() });
        for pair in mined.history.windows(2) {
            assert!(
                pair[1].best >= pair[0].best - 1e-12,
                "generation {} fell from {} to {}", pair[1].generation, pair[0].best, pair[1].best
            );
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_model() {
        let l = log(&[(&[0, 1], 3), (&[0, 2], 2)], &["a", "b", "c"]);
        let first = run(&l, Options { seed: 4, generations: 8, ..Options::default() });
        let again = run(&l, Options { seed: 4, generations: 8, ..Options::default() });
        assert_eq!(first.tree.nodes.len(), again.tree.nodes.len());
        assert_eq!(first.score, again.score);
    }

    #[test]
    fn a_run_can_be_stopped_and_still_returns_its_best_model_so_far() {
        let l = log(&[(&[0, 1, 2], 4)], &["a", "b", "c"]);
        let mut seen = 0;
        let mined = mine(&l, &Options { seed: 2, generations: 25, target: 2.0, ..Options::default() }, &mut |_| {
            seen += 1;
            seen < 3
        });
        assert_eq!(mined.history.len(), 3, "stopped when asked");
        assert!(mined.stats.nodes > 0, "and still produced a tree");
    }

    #[test]
    fn reaching_the_target_stops_early_and_says_so() {
        let l = log(&[(&[0], 10)], &["a"]);
        let mined = run(&l, Options { seed: 6, generations: 50, target: 0.5, ..Options::default() });
        assert!(mined.stats.converged);
        assert!(mined.stats.generations < 50);
    }

    #[test]
    fn scoring_is_cached_across_generations() {
        let l = log(&[(&[0, 1], 6)], &["a", "b"]);
        let mined = run(&l, Options { seed: 8, generations: 12, ..Options::default() });
        assert!(
            mined.stats.cached > mined.stats.evaluated / 2,
            "{} cached against {} evaluated", mined.stats.cached, mined.stats.evaluated
        );
    }
}
