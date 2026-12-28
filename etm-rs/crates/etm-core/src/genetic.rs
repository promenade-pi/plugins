//! Population, selection, crossover, mutation.
//!
//! What makes a genetic algorithm workable on process models is the
//! *representation*: a process tree is sound by construction, so every
//! crossover and every mutation produces another sound model. A search over
//! Petri nets has to spend most of its effort discarding nonsense — that is
//! the paper's argument for trees, and `tests/invariants.rs` checks that the
//! claim survives contact with this implementation.
//!
//! Everything here is deterministic given a seed. A genetic algorithm that
//! cannot be re-run identically is not reproducible research, and a run whose
//! result moves when nothing changed is one nobody can debug.

use tree_gen_core::rng::Rng;
use tree_gen_core::tree::{Node, Operator};

/// The Evolutionary Tree Miner's tree language: the four classical
/// operators. Promenade's inclusive choice is deliberately absent — see
/// `net::to_candidate`.
pub const OPERATORS: [Operator; 4] =
    [Operator::Sequence, Operator::Xor, Operator::Parallel, Operator::Loop];

fn operator(rng: &mut Rng) -> Operator {
    OPERATORS[rng.below(OPERATORS.len())]
}

/// A leaf: an activity from the log, or occasionally a silent step.
fn leaf(rng: &mut Rng, activities: &[String], tau: f64) -> Node {
    if activities.is_empty() || rng.unit() < tau {
        Node::Tau
    } else {
        Node::Activity(activities[rng.below(activities.len())].clone())
    }
}

/// A loop needs exactly two children (body, redo); the others need at least
/// two to mean anything.
fn arity(op: Operator, rng: &mut Rng) -> usize {
    if op == Operator::Loop {
        2
    } else {
        2 + rng.below(2)
    }
}

/// A random tree of roughly `leaves` activity leaves.
pub fn random(rng: &mut Rng, activities: &[String], leaves: usize, tau: f64) -> Node {
    if leaves <= 1 {
        return leaf(rng, activities, tau);
    }
    let op = operator(rng);
    let children = arity(op, rng).min(leaves);
    // Split the budget as evenly as the arity allows, with the remainder
    // going to the first children — a deterministic split, so the same seed
    // gives the same shape.
    let each = leaves / children;
    let mut extra = leaves % children;
    let kids: Vec<Node> = (0..children)
        .map(|_| {
            let mut budget = each;
            if extra > 0 {
                budget += 1;
                extra -= 1;
            }
            random(rng, activities, budget.max(1), tau)
        })
        .collect();
    Node::Op(op, kids)
}

/// The starting population.
///
/// Sizes are spread across the range rather than all drawn from one
/// distribution: a population that starts uniformly small cannot reach a
/// large model except through many lucky mutations, and one that starts
/// uniformly large never finds the simple answer. The first individual is
/// always the flat choice over every activity — the most permissive model
/// there is, which gives the search a guaranteed high-fitness starting point
/// to trade away.
pub fn seed_population(rng: &mut Rng, activities: &[String], size: usize, tau: f64) -> Vec<Node> {
    let mut population = Vec::with_capacity(size);
    if !activities.is_empty() {
        let any = Node::Op(
            Operator::Loop,
            vec![
                Node::Op(
                    Operator::Xor,
                    activities.iter().map(|a| Node::Activity(a.clone())).collect(),
                ),
                Node::Tau,
            ],
        );
        population.push(any);
    }
    let alphabet = activities.len().max(1);
    while population.len() < size {
        let leaves = 1 + rng.below(alphabet.saturating_mul(2).max(2));
        population.push(random(rng, activities, leaves, tau).fold());
    }
    population.truncate(size);
    population
}

/// Every node of a tree, as a path of child indices from the root.
fn paths(node: &Node, prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    out.push(prefix.clone());
    if let Node::Op(_, children) = node {
        for (i, child) in children.iter().enumerate() {
            prefix.push(i);
            paths(child, prefix, out);
            prefix.pop();
        }
    }
}

fn all_paths(node: &Node) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    paths(node, &mut Vec::new(), &mut out);
    out
}

fn at<'a>(node: &'a Node, path: &[usize]) -> &'a Node {
    match path.split_first() {
        None => node,
        Some((head, rest)) => at(&node.children()[*head], rest),
    }
}

fn replace_at(node: &Node, path: &[usize], with: Node) -> Node {
    match path.split_first() {
        None => with,
        Some((head, rest)) => match node {
            Node::Op(op, children) => {
                let mut kids = children.clone();
                kids[*head] = replace_at(&children[*head], rest, with);
                Node::Op(*op, kids)
            }
            other => other.clone(),
        },
    }
}

/// Swaps a random subtree of one parent with a random subtree of the other.
///
/// The classic subtree crossover, and the reason a tree representation is
/// worth the trouble: any subtree of a sound tree is itself a sound tree, so
/// the child needs no repair.
pub fn crossover(rng: &mut Rng, left: &Node, right: &Node) -> Node {
    let left_paths = all_paths(left);
    let right_paths = all_paths(right);
    let cut = &left_paths[rng.below(left_paths.len())];
    let graft = at(right, &right_paths[rng.below(right_paths.len())]).clone();
    replace_at(left, cut, graft).fold()
}

/// One random change.
///
/// The five kinds are the paper's: they can grow a tree, shrink it, re-label
/// it or re-shape it, which between them reach every tree from every other.
/// A search with only growing mutations bloats; one with only shrinking
/// mutations collapses to a single leaf and stays there.
pub fn mutate(rng: &mut Rng, tree: &Node, activities: &[String], tau: f64) -> Node {
    let candidates = all_paths(tree);
    let path = candidates[rng.below(candidates.len())].clone();
    let target = at(tree, &path).clone();

    let mutated = match rng.below(5) {
        // Replace a subtree with a fresh random one.
        0 => {
            let leaves = 1 + rng.below(3);
            random(rng, activities, leaves, tau)
        }
        // Change what a node does, keeping its children.
        1 => match &target {
            Node::Op(_, children) => {
                let op = operator(rng);
                let mut kids = children.clone();
                // A loop takes exactly two children; anything else keeps what
                // it had. Truncating rather than refusing keeps the operator
                // set genuinely reachable from any node.
                if op == Operator::Loop && kids.len() != 2 {
                    kids.truncate(2);
                    while kids.len() < 2 {
                        kids.push(leaf(rng, activities, tau));
                    }
                }
                Node::Op(op, kids)
            }
            _ => leaf(rng, activities, tau),
        },
        // Grow: wrap the node in a new operator beside a new leaf.
        2 => {
            let op = operator(rng);
            let other = leaf(rng, activities, tau);
            if rng.unit() < 0.5 {
                Node::Op(op, vec![target, other])
            } else {
                Node::Op(op, vec![other, target])
            }
        }
        // Shrink: replace an operator node with one of its children.
        3 => match &target {
            Node::Op(_, children) => children[rng.below(children.len())].clone(),
            _ => Node::Tau,
        },
        // Re-label a leaf.
        _ => match &target {
            Node::Op(op, children) => Node::Op(*op, children.clone()),
            _ => leaf(rng, activities, tau),
        },
    };

    replace_at(tree, &path, mutated).fold()
}

/// Picks the best of `size` random individuals.
///
/// Tournament rather than fitness-proportionate selection: it does not care
/// about the *scale* of the scores, only their order, which matters here
/// because the weighted score is a mean of four numbers in `[0, 1]` and its
/// spread across a population is small.
pub fn tournament(rng: &mut Rng, scores: &[f64], size: usize) -> usize {
    let mut best = rng.below(scores.len());
    for _ in 1..size.max(1) {
        let challenger = rng.below(scores.len());
        if scores[challenger] > scores[best] {
            best = challenger;
        }
    }
    best
}

/// How many nodes a tree has, for the size cap.
pub fn size(tree: &Node) -> usize {
    tree.count(|_| true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activities(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("a{i}")).collect()
    }

    /// Whether a tree is one this crate is willing to convert: no empty
    /// operator, and every loop binary.
    fn well_formed(node: &Node) -> bool {
        match node {
            Node::Op(op, children) => {
                if children.is_empty() {
                    return false;
                }
                if *op == Operator::Loop && children.len() != 2 {
                    return false;
                }
                children.iter().all(well_formed)
            }
            _ => true,
        }
    }

    #[test]
    fn a_random_tree_is_well_formed_and_uses_only_the_papers_operators() {
        let mut rng = Rng::new(7);
        for _ in 0..500 {
            let leaves = 1 + rng.below(12);
            let tree = random(&mut rng, &activities(6), leaves, 0.15).fold();
            assert!(well_formed(&tree), "{tree:?}");
            fn no_or(node: &Node) -> bool {
                match node {
                    Node::Op(Operator::Or, _) => false,
                    Node::Op(_, children) => children.iter().all(no_or),
                    _ => true,
                }
            }
            assert!(no_or(&tree), "an inclusive choice has no place in this search");
        }
    }

    #[test]
    fn crossover_and_mutation_keep_a_tree_well_formed() {
        let mut rng = Rng::new(11);
        let names = activities(5);
        let mut population = seed_population(&mut rng, &names, 12, 0.2);
        for _ in 0..800 {
            let a = rng.below(population.len());
            let b = rng.below(population.len());
            let child = crossover(&mut rng, &population[a], &population[b]);
            assert!(well_formed(&child), "crossover produced {child:?}");
            let grown = mutate(&mut rng, &child, &names, 0.2);
            assert!(well_formed(&grown), "mutation produced {grown:?}");
            population[a] = grown;
        }
    }

    #[test]
    fn the_first_individual_can_replay_anything() {
        let mut rng = Rng::new(3);
        let names = activities(4);
        let population = seed_population(&mut rng, &names, 5, 0.2);
        // A loop around a choice over every activity: any sequence at all.
        match &population[0] {
            Node::Op(Operator::Loop, children) => match &children[0] {
                Node::Op(Operator::Xor, leaves) => assert_eq!(leaves.len(), names.len()),
                other => panic!("expected a choice over every activity, got {other:?}"),
            },
            other => panic!("expected a loop, got {other:?}"),
        }
    }

    #[test]
    fn a_tournament_prefers_a_better_individual() {
        let mut rng = Rng::new(5);
        let scores = vec![0.1, 0.9, 0.2, 0.3];
        let wins = (0..400).filter(|_| tournament(&mut rng, &scores, 3) == 1).count();
        // Sampling is with replacement, so the best of four wins exactly when
        // it appears in the sample of three: 1 - (3/4)³ ≈ 0.58, or about 231
        // of 400. The point of the test is that selection has *pressure* and
        // is not deterministic — a tournament that always picked the best
        // would collapse the population's diversity in a few generations.
        assert!((180..300).contains(&wins), "the best of four won {wins} of 400 tournaments of three");
    }

    #[test]
    fn the_same_seed_gives_the_same_population() {
        let names = activities(5);
        let first = seed_population(&mut Rng::new(42), &names, 20, 0.2);
        let again = seed_population(&mut Rng::new(42), &names, 20, 0.2);
        assert_eq!(first, again);
    }
}
