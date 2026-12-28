//! The executable invariants.
//!
//! A genetic algorithm is the hardest kind of code to know is right: it
//! *always* returns a model, the model always looks plausible, and a broken
//! fitness function produces a confident answer to the wrong question. None
//! of that shows up in a screenshot, and none of it shows up in a score —
//! the score is the thing that would be wrong.
//!
//! So every check here is against something outside this crate:
//!
//! 1. **Every candidate is a sound workflow net.** The paper's argument for
//!    a tree representation is that crossover and mutation cannot break
//!    soundness. That is checked against `soundness-core`, which knows
//!    nothing about trees — on the trees the search actually produces, after
//!    hundreds of crossovers and mutations, not just on the initial ones.
//! 2. **A model that *is* the log scores a perfect replay fitness.** The log
//!    is built by playing a known tree out (`playout-core`), so the right
//!    answer is known before the scorer runs. A fitness function that cannot
//!    recognise its own model is measuring something else.
//! 3. **The search never loses its best model.** Elitism is one line, and
//!    without it a run can end worse than it started.
//! 4. **A run is reproducible from its seed.**
//! 5. **A planted process is rediscovered.** Play a known tree out, mine the
//!    log, and the mined model must replay it.
//! 6. **What the miner returns is itself sound** — the end-to-end form of 1.
//!
//! `ETM_CHECK_ROUNDS` raises the round count; the default is what
//! `package.sh` gates on.

use etm_core::fitness::{score, Log, Weights};
use etm_core::net::{to_bpmn_tree, to_candidate};
use etm_core::{genetic, mine, Options};
use soundness_core::report::Verdict;
use tree_gen_core::rng::Rng;
use tree_gen_core::tree::{Node, Operator};

fn rounds(default: usize) -> usize {
    std::env::var("ETM_CHECK_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn activities(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("a{i}")).collect()
}

/// A tree, through both other plugins' crates, to a soundness verdict.
fn verdict(tree: &Node) -> Option<Verdict> {
    let payload = to_bpmn_tree(tree);
    let bpmn = bpmn_core::from_process_tree::from_process_tree(&payload).ok()?;
    let net = bpmn_core::to_petri_net::to_petri_net(&bpmn).ok()?;
    let raw: soundness_core::RawNet =
        serde_json::from_value(serde_json::to_value(&net).ok()?).ok()?;
    let report = soundness_core::analyse(
        &soundness_core::normalize(raw),
        &soundness_core::Options::default(),
    );
    Some(report.summary.verdict)
}

/// The language of a tree, as a variant set — the log it would produce.
fn log_of(tree: &Node, activity_names: &[String], variants: usize) -> Log {
    let payload = to_bpmn_tree(tree);
    let bpmn = bpmn_core::from_process_tree::from_process_tree(&payload).expect("BPMN");
    let net = bpmn_core::to_petri_net::to_petri_net(&bpmn).expect("a net");
    let raw: soundness_core::RawNet =
        serde_json::from_value(serde_json::to_value(&net).unwrap()).unwrap();
    let normalized = soundness_core::normalize(raw);

    let enumeration = playout_core::extensive::enumerate(
        &normalized,
        &playout_core::Options {
            mode: playout_core::Mode::Extensive,
            variants,
            max_length: 40,
            max_states: 50_000,
            ..playout_core::Options::default()
        },
    );

    let index: std::collections::HashMap<&str, u32> =
        activity_names.iter().enumerate().map(|(i, n)| (n.as_str(), i as u32)).collect();
    let mut seen: Vec<(Vec<u32>, u32)> = Vec::new();
    for sequence in &enumeration.sequences {
        // A firing sequence is transitions; a trace is the visible ones.
        let trace: Vec<u32> = sequence
            .iter()
            .filter_map(|&t| normalized.labels[t].as_ref())
            .filter_map(|label| index.get(label.as_str()).copied())
            .collect();
        if trace.is_empty() {
            continue;
        }
        match seen.iter_mut().find(|(existing, _)| *existing == trace) {
            Some((_, count)) => *count += 1,
            None => seen.push((trace, 1)),
        }
    }
    Log { variants: seen, activities: activity_names.to_vec() }
}

// --- the invariants -----------------------------------------------------

#[test]
fn every_candidate_the_search_can_produce_is_a_sound_workflow_net() {
    let mut rng = Rng::new(0x50_1D_0000_0001);
    let names = activities(6);
    let mut population = genetic::seed_population(&mut rng, &names, 16, 0.2);

    let mut checked = 0usize;
    for round in 0..rounds(400) {
        let a = rng.below(population.len());
        let b = rng.below(population.len());
        let child = genetic::crossover(&mut rng, &population[a], &population[b]);
        let child = if rng.unit() < 0.5 {
            genetic::mutate(&mut rng, &child, &names, 0.2)
        } else {
            child
        };

        // A tree over the node cap is not one the search would score, so it
        // is not one this invariant is about.
        if genetic::size(&child) <= 120 {
            match verdict(&child) {
                Some(v) => {
                    assert_eq!(v, Verdict::Sound, "round {round}: {child:?}");
                    checked += 1;
                }
                None => panic!("round {round}: a candidate did not convert to a net: {child:?}"),
            }
        }
        population[a] = child;
    }
    assert!(checked > rounds(400) / 2, "only {checked} candidates were actually checked");
}

#[test]
fn a_model_that_is_the_log_replays_it_perfectly() {
    let mut rng = Rng::new(0xF17_0000_0002);
    let names = activities(5);
    let mut perfect = 0usize;
    let total = rounds(60);

    for round in 0..total {
        let leaves = 2 + rng.below(5);
        let tree = genetic::random(&mut rng, &names, leaves, 0.1).fold();
        if genetic::size(&tree) > 40 {
            continue;
        }
        let log = log_of(&tree, &names, 60);
        if log.variants.is_empty() {
            continue;
        }
        let candidate = match to_candidate(&tree, &log.ids(), names.len()) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let dimensions = score(&tree, &candidate, &log, &Weights::default());
        assert!(
            dimensions.fitness > 0.999,
            "round {round}: a model scored {} against the log it generated: {tree:?}",
            dimensions.fitness
        );
        perfect += 1;
    }
    assert!(perfect > total / 3, "only {perfect} of {total} rounds produced a usable log");
}

#[test]
fn the_search_never_loses_its_best_model() {
    let mut rng = Rng::new(0xE1_17E_0000_0003_u64);
    for round in 0..rounds(20) {
        let names = activities(3 + rng.below(3));
        let leaves = 3 + rng.below(4);
        let seed_tree = genetic::random(&mut rng, &names, leaves, 0.1).fold();
        let log = log_of(&seed_tree, &names, 40);
        if log.variants.is_empty() {
            continue;
        }
        let mined = mine(
            &log,
            &Options { seed: rng.next_u64(), population: 16, generations: 12, ..Options::default() },
            &mut |_| true,
        );
        for pair in mined.history.windows(2) {
            assert!(
                pair[1].best >= pair[0].best - 1e-12,
                "round {round}: generation {} fell from {} to {}",
                pair[1].generation, pair[0].best, pair[1].best
            );
        }
    }
}

#[test]
fn a_run_is_reproducible_from_its_seed() {
    let mut rng = Rng::new(0x5EED_0000_0004);
    for round in 0..rounds(12) {
        let names = activities(4);
        let tree = genetic::random(&mut rng, &names, 4, 0.1).fold();
        let log = log_of(&tree, &names, 30);
        if log.variants.is_empty() {
            continue;
        }
        let options = Options { seed: 7, population: 14, generations: 8, ..Options::default() };
        let first = mine(&log, &options, &mut |_| true);
        let again = mine(&log, &options, &mut |_| true);
        assert_eq!(first.score, again.score, "round {round}");
        assert_eq!(first.stats.nodes, again.stats.nodes, "round {round}");
        assert_eq!(
            serde_json::to_string(&first.tree).unwrap(),
            serde_json::to_string(&again.tree).unwrap(),
            "round {round}: the same seed produced a different tree"
        );
    }
}

#[test]
fn a_planted_process_is_rediscovered_and_what_comes_back_is_sound() {
    // A plain sequence with an optional step and a repeat — the shapes a
    // miner has to get right, small enough that the search can actually
    // reach the answer in a test's budget.
    let names = activities(4);
    let planted = Node::Op(
        Operator::Sequence,
        vec![
            Node::Activity(names[0].clone()),
            Node::Op(Operator::Xor, vec![Node::Activity(names[1].clone()), Node::Tau]),
            Node::Op(Operator::Loop, vec![Node::Activity(names[2].clone()), Node::Tau]),
            Node::Activity(names[3].clone()),
        ],
    );
    let log = log_of(&planted, &names, 40);
    assert!(log.variants.len() > 2, "the planted process should produce several variants");

    let mined = mine(
        &log,
        &Options { seed: 3, population: 60, generations: 60, ..Options::default() },
        &mut |_| true,
    );

    assert!(
        mined.score.fitness > 0.95,
        "the miner returned a model that replays {} of the log it was given",
        mined.score.fitness
    );

    // And the model it returns is sound — the end-to-end form of the
    // representation's promise.
    let payload: bpmn_core::process_tree::ProcessTreePayload =
        serde_json::from_value(serde_json::to_value(&mined.tree).unwrap()).unwrap();
    let bpmn = bpmn_core::from_process_tree::from_process_tree(&payload).expect("BPMN");
    let net = bpmn_core::to_petri_net::to_petri_net(&bpmn).expect("a net");
    let raw: soundness_core::RawNet =
        serde_json::from_value(serde_json::to_value(&net).unwrap()).unwrap();
    let report = soundness_core::analyse(
        &soundness_core::normalize(raw),
        &soundness_core::Options::default(),
    );
    assert_eq!(report.summary.verdict, Verdict::Sound, "the mined model is not sound");
}

