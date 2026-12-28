# The search and the four dimensions

## One generation

1. **Score** every candidate. A tree is converted to a Petri net
   (`bpmn-core`), and the net is aligned against each trace variant
   (`alignment-core`). Three of the four dimensions fall out of that one pass.
2. **Keep** the best few untouched — the elite. Without this a run can end
   worse than it started, which is the single easiest thing to get wrong.
3. **Breed** the rest: pick parents by tournament, cross them, mutate the
   child.

Candidates are cached by their printed shape. Populations are full of
duplicates — elitism copies the best forward unchanged every generation, and
crossover between similar parents often reproduces one of them — and scoring
is the only expensive thing here. On a typical run about half of all
evaluations are cache hits.

## The four dimensions

**Replay fitness.** `1 − cost / worst`, weighted by variant frequency, where
`cost` is the optimal alignment cost and `worst` is skipping every event and
then taking the cheapest path through the model. Identical to what the
conformance-checking plugin reports, because it is the same code.

**Precision.** Escaping edges: at every marking the log's own replay stood at,
compare what the model *enables* with what the log actually *took*. Also
identical to the conformance plugin's.

There is one thing this measure cannot see, and it is worth knowing: a loop
around a choice over the whole alphabet allows every sequence of activities
and still scores precision 1.0 against a log that used every activity, because
the loop returns to the same marking each time and at that marking the log did
take every enabled activity. The extra behaviour is in the ordering, which a
marking-indexed measure cannot distinguish. This is a property of the measure
rather than a defect — and it is exactly why four dimensions are weighted
rather than one trusted: simplicity and generalization are what actually hold
such a model back in the search.

**Generalization.** `1 − mean(1/√executions)` over the tree's activity leaves.
A node seen once is barely evidence; a node seen a hundred times is. A leaf
the log never executes is the worst case and scores zero.

**Simplicity.** `1 − (duplicates + missing) / (leaves + log activities)`. An
activity appearing twice in the tree is a duplicate; one in the log appearing
nowhere in the tree is missing. Both are real costs to a reader, and both are
things a genetic search produces happily if nothing charges for them — a tree
can always improve its fitness by adding another copy of an activity.

The overall score is the weighted mean, normalised, so only the ratios of the
weights matter.

## Why a tree and not a net

Because every subtree of a sound tree is a sound tree. Crossover swaps
subtrees and mutation replaces one, so every child is sound by construction
and none of them needs repairing or discarding. A search over Petri nets
spends most of its effort producing nonsense and throwing it away.

That claim is checked rather than repeated: `invariants.rs` runs hundreds of
crossovers and mutations and puts every candidate through `soundness-core`.

## Mutation

Five kinds, which between them can reach any tree from any other:

| Kind | Effect |
|---|---|
| replace | a random subtree becomes a fresh random one |
| re-operate | a node changes what it does, keeping its children |
| grow | a node is wrapped in a new operator beside a new leaf |
| shrink | an operator node is replaced by one of its children |
| re-label | a leaf changes which activity it is |

A search with only growing mutations bloats; one with only shrinking mutations
collapses to a single leaf and stays there.

## The seeded first individual

The population always starts with one specific tree: a loop around a choice
over every activity in the log. It replays *anything*, so it gives the search
a guaranteed high-fitness starting point to trade away — and its precision,
generalization and simplicity are all poor, so there is somewhere to trade to.

## Costs

The scan reduces the log to variants, so a log's case count stops mattering
after it. One generation costs `population × variants` alignments minus the
cache hits, and that product is the only thing worth tuning when a run is too
slow.
