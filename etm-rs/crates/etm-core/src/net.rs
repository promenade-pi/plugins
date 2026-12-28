//! A candidate process tree, as something an alignment can be run against.
//!
//! The genetic search works on trees; the score works on nets. This is the
//! step between, and it is on the hot path — a run converts and scores
//! thousands of candidates — so it goes straight from `tree_gen_core::Node`
//! to `alignment_core::Model` through the in-memory shapes, never through a
//! serialised payload.
//!
//! Nothing here is new mathematics. `bpmn-core` already turns a process tree
//! into a block-structured Petri net, and that conversion is the one the
//! tree generator's own soundness invariant depends on; reusing it is what
//! makes "every candidate is sound" a property this crate inherits rather
//! than one it has to re-establish.

use alignment_core::Model;
use bpmn_core::process_tree::{ProcessTreeNode, ProcessTreePayload as BpmnTree};
use std::collections::HashMap;
use tree_gen_core::tree::Node;

/// Flattens a tree into `bpmn-core`'s indexed payload.
pub fn to_bpmn_tree(root: &Node) -> BpmnTree {
    let mut nodes: Vec<ProcessTreeNode> = Vec::new();

    fn walk(node: &Node, nodes: &mut Vec<ProcessTreeNode>) -> usize {
        let at = nodes.len();
        nodes.push(ProcessTreeNode { operator: None, label: None, children: Vec::new() });
        match node {
            Node::Activity(name) => nodes[at].label = Some(name.clone()),
            // A tau leaf is both fields absent, which is exactly the default
            // pushed above.
            Node::Tau => {}
            Node::Op(op, children) => {
                nodes[at].operator = Some(op.wire().to_string());
                let kids: Vec<usize> = children.iter().map(|c| walk(c, nodes)).collect();
                nodes[at].children = kids;
            }
        }
        at
    }

    let root_index = walk(root, &mut nodes);
    BpmnTree { root: root_index, nodes, activities: Vec::new() }
}

/// Why a candidate could not be scored. Each is a property of the tree, not
/// an error in the run: the search produces these and moves on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unscorable {
    /// The tree does not convert — an inclusive choice whose OR-join has no
    /// local replacement is the realistic case.
    NoNet(String),
    /// The net is larger than the alignment's marking representation allows.
    /// Effectively a size limit on candidates, and a useful one: a tree that
    /// big has lost to a smaller one on simplicity anyway.
    TooLarge(String),
}

/// One candidate, converted and ready to score.
pub struct Candidate {
    pub model: Model,
    /// Activity id of each *labelled* leaf, in tree order. Ids outside the
    /// log's range mark a leaf naming an activity the log never records.
    pub leaf_activities: Vec<u32>,
    pub transitions: usize,
    pub places: usize,
}

/// Converts a tree to a model whose transition labels are resolved into the
/// log's own activity ids.
///
/// A leaf naming something the log does not contain gets an id at or above
/// the log's alphabet size. That id can never appear in a trace, so such a
/// transition never syncs and always costs a model move — which is the
/// honest reading. Mapping it to *silent* instead would cost nothing and
/// quietly reward a model for inventing work.
pub fn to_candidate(root: &Node, ids: &HashMap<String, u32>, alphabet: usize) -> Result<Candidate, Unscorable> {
    let tree = to_bpmn_tree(root);
    let bpmn = bpmn_core::from_process_tree::from_process_tree(&tree)
        .map_err(|e| Unscorable::NoNet(e))?;
    // No OR-join handling, because the search never produces an inclusive
    // choice: the Evolutionary Tree Miner's tree language is the four
    // classical operators, and Promenade's `Or` is an extension that belongs
    // to the importers. A tree that reaches here therefore always has a
    // plain Petri net — see `genetic::OPERATORS`.
    let net = bpmn_core::to_petri_net::to_petri_net(&bpmn).map_err(Unscorable::NoNet)?;

    let mut unknown = alphabet as u32;
    let mut leaf_activities = Vec::new();
    let activity_of: Vec<Option<u32>> = net
        .labels
        .iter()
        .map(|label| match label {
            None => None,
            Some(name) => {
                let id = match ids.get(name) {
                    Some(id) => *id,
                    None => {
                        let id = unknown;
                        unknown += 1;
                        id
                    }
                };
                leaf_activities.push(id);
                Some(id)
            }
        })
        .collect();

    let places = net.places.len();
    let model = Model::from_parts(
        places,
        &activity_of,
        &net.place_to_transition.iter().map(|&(p, t)| (p as usize, t as usize)).collect::<Vec<_>>(),
        &net.transition_to_place.iter().map(|&(t, p)| (t as usize, p as usize)).collect::<Vec<_>>(),
        &net.initial_marking.iter().map(|&p| p as usize).collect::<Vec<_>>(),
        &net.final_marking.iter().map(|&p| p as usize).collect::<Vec<_>>(),
    )
    .map_err(Unscorable::TooLarge)?;

    Ok(Candidate { model, leaf_activities, transitions: activity_of.len(), places })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tree_gen_core::tree::Operator;

    fn ids(names: &[&str]) -> HashMap<String, u32> {
        names.iter().enumerate().map(|(i, n)| (n.to_string(), i as u32)).collect()
    }

    fn seq(children: Vec<Node>) -> Node {
        Node::Op(Operator::Sequence, children)
    }

    #[test]
    fn a_tree_becomes_a_net_whose_labels_are_the_logs_activity_ids() {
        let tree = seq(vec![Node::Activity("a".into()), Node::Activity("b".into())]);
        let candidate = to_candidate(&tree, &ids(&["a", "b"]), 2).expect("convertible");
        let mut labelled: Vec<u32> = candidate.model.activity_of.iter().flatten().copied().collect();
        labelled.sort_unstable();
        assert_eq!(labelled, vec![0, 1]);
    }

    #[test]
    fn a_leaf_the_log_never_records_can_never_sync() {
        // "c" is not in the log's alphabet of two, so it must not collide
        // with a real id and must not become silent.
        let tree = seq(vec![Node::Activity("a".into()), Node::Activity("c".into())]);
        let candidate = to_candidate(&tree, &ids(&["a", "b"]), 2).expect("convertible");
        let labelled: Vec<u32> = candidate.model.activity_of.iter().flatten().copied().collect();
        assert!(labelled.contains(&0), "the known activity keeps its id");
        assert!(labelled.iter().any(|&id| id >= 2), "the unknown one is outside the alphabet");
        assert_eq!(candidate.model.silent.len(), candidate.model.activity_of.iter().filter(|a| a.is_none()).count());
    }

    #[test]
    fn a_tau_leaf_becomes_a_silent_transition() {
        let tree = Node::Op(Operator::Xor, vec![Node::Activity("a".into()), Node::Tau]);
        let candidate = to_candidate(&tree, &ids(&["a"]), 1).expect("convertible");
        assert!(!candidate.model.silent.is_empty(), "the tau leaf is silent in the net");
    }
}
