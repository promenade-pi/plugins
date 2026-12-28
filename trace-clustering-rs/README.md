# Trace Clustering

> Song, M., Günther, C.W. & van der Aalst, W.M.P. (2008).
> *Trace Clustering in Process Mining.* BPM Workshops, LNBIP 17, 109–120.

A discovered model of a log that contains three different ways of working is a
model of none of them: every path of all three is in it, joined by choices
nobody ever makes. That is the usual reason a real log produces spaghetti, and
filtering does not fix it, because the three ways of working are not something
you can name in advance — they are what you are trying to find.

This plugin groups the cases by how they behave, and then lets you **turn any
group into a log of its own** and mine it separately.

## What it does

Every case becomes a **profile** — the paper's idea, and the part that matters.
A profile is a vector of counts, from one or more perspectives:

| Perspective | What it counts | Default |
|---|---|---|
| **What was done** | occurrences of each activity | on |
| **In what order** | occurrences of each `a → b` directly-follows pair | on |
| **How long it took** | case duration, number of events, mean gap between events | off |
| **Who did it** | occurrences of each resource | off |

Two profiles have a **distance** (Euclidean, cosine, Jaccard or Hamming — the
paper's four), the closest two profiles are joined over and over into a **merge
tree**, and the tree is **cut** at some number of clusters.

The cut is the only parameter nobody can set in advance, and it is the only one
the tree does not depend on. So the tree is built once and held, and moving the
cluster-count slider re-cuts it — on a log where building it took seconds, the
answer changes instantly. The **silhouette** is scored at every cut in the same
single pass, which is what the curve at the top of the Clusters panel is: the
evidence for where to stop, rather than a number you had to guess.

## Turning a cluster into a log

Each cluster in the Clusters panel has an **Extract as a log** button. It
creates a real event log containing that cluster's cases — with every column,
attribute and relation intact — which every miner, view and action in the
workspace then treats like any other log.

It copies nothing. The new log is a plan of database views over the original,
so extracting eight clusters of a 300 MB log costs eight catalog entries.

## Reading the result

- **Clusters** — the list, with what each cluster does that the log does not
  (the ratio, not the difference: an activity common everywhere says nothing,
  and one that happens only here says everything), the most typical case in it,
  and the extract button.
- **Merge tree** — the top of the dendrogram with the cut drawn on it. A cut
  with clear vertical space before the next merge is one the data supports; a
  cut through a dense ladder of merges at the same height split something
  arbitrary.

## What it is not

It is not a way to split a log by something you already know. If the groups are
"per region" or "per product", that is a filter, and a filter will be exact
where this is a guess.

It is also not a claim that the clusters are *real*. Clustering always returns
clusters. The silhouette curve is there so the answer can be disbelieved.

## Limits

- The distance matrix is quadratic in the number of **distinct profiles**, not
  in the number of cases: identical cases are one point, weighted by how many
  they stand for. Above the profile cap (3000 by default) the most common
  profiles build the tree and the rest join the cluster they are nearest to —
  the Clusters panel says how many cases that was.
- Ward's linkage assumes a Euclidean distance. With another metric it still
  runs, as a heuristic rather than as Ward's criterion.
- Centroid and median linkage are not offered: the fast algorithm used here is
  only valid for linkages where merging two clusters cannot pull the result
  closer to a third, which those two violate.

## Building

```bash
./package.sh
```

Runs the Rust tests — including the invariants below — then `wasm-pack`, then
the view bundles, then the archive.

## The invariants

`crates/trace-clustering-core/tests/invariants.rs`. Clustering has no ground
truth, which is exactly why it needs them: a clustering that is subtly wrong
looks precisely like one that is right.

1. **The fast algorithm finds the tree the definitions describe.** The
   nearest-neighbour chain is an O(n²) shortcut for an O(n³) search; it is
   checked against that search, with every cluster distance computed from its
   definition rather than from the recurrence the implementation uses, for all
   four linkages.
2. **A merge is never lower than the merges beneath it.**
3. **Every cut is a partition, and the cuts are nested.**
4. **The one-pass silhouette ladder is the silhouette computed from scratch.**
5. **Planted behaviours come back out.**
6. **Every case ends up in exactly one cluster** — including the ones assigned
   after the tree was built, without which extracting a cluster as a log would
   quietly lose or duplicate cases.
7. **The answer does not depend on the order the cases arrived in.**
