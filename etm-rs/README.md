# Evolutionary Tree Miner

> Buijs, J.C.A.M., van Dongen, B.F. & van der Aalst, W.M.P. (2012).
> *A genetic algorithm for discovering process trees.* IEEE CEC, 1–8.

Every other miner in this workspace builds a model out of the log by a fixed
recipe: count the directly-follows pairs, cut them a particular way, emit the
result. Each recipe contains one unstated opinion about what a *good* model
is, and none of them lets you disagree with it.

This one searches. It keeps a population of candidate process trees, scores
each against the log on four dimensions, breeds the survivors, and returns the
best tree it found. **The weights are yours** — which is the entire reason it
is worth having alongside the fast miners.

| Dimension | What it asks |
|---|---|
| **Replay fitness** | Can the model replay the log? |
| **Precision** | Does it allow behaviour the log never shows? |
| **Generalization** | Is each part of it supported by repeated use? |
| **Simplicity** | Is it small for what it has to express? |

A model that replays everything and forbids nothing, and one that allows
exactly the log and nothing more, are both *correct* answers to badly-posed
questions. Which you want depends on what you are doing with it, and that is a
parameter here rather than a decision baked into an algorithm.

## What it costs

Minutes where the Inductive Miner is milliseconds. Use it when you already
know what is wrong with the fast answer and can say *how* — too permissive,
too specific, too large. Those are the weights.

The result is stochastic but **reproducible**: the same seed, log and
parameters give the same model. Every generation's best and mean score is in
the artifact, so a run that converged and a run that was still climbing when
it ran out of generations can be told apart.

## Why it is not a from-scratch project

Almost none of this is new code. The miner is assembled out of four other
plugins' crates:

| From | Used for |
|---|---|
| `tree-gen-core` (Process Tree Generator) | the tree, its random generation, the folding |
| `bpmn-core` (BPMN) | turning a candidate into a Petri net |
| `alignment-core` (Conformance Checking) | replay fitness and precision |
| `soundness-core`, `playout-core` | the invariants — see below |

The alignment half of the conformance plugin was extracted into its own crate
for this (`run.promenade.alignment` 0.4.0), so the numbers this miner
optimises are the same numbers the workspace reports afterwards. A miner that
optimised its own private definition of fitness would be optimising the wrong
thing.

## The invariants

`crates/etm-core/tests/invariants.rs`, gated by `./package.sh`. A genetic
algorithm is the hardest kind of code to know is right: it always returns a
model, the model always looks plausible, and a broken fitness function gives a
confident answer to the wrong question.

1. **Every candidate is a sound workflow net** — checked with `soundness-core`
   on the trees the search actually produces, after hundreds of crossovers and
   mutations. This is the paper's argument for a tree representation, and it
   is checked rather than assumed.
2. **A model that *is* the log replays it perfectly** — the log is built by
   playing a known tree out with `playout-core`, so the right answer is known
   before the scorer runs.
3. **The search never loses its best model.**
4. **A run is reproducible from its seed.**
5. **A planted process is rediscovered, and what comes back is sound.**

Invariant 4 found a real defect — in another plugin. `bpmn-core`'s
block-structuring pass chose which region to reduce next by iterating a
`HashMap`'s keys, so the same process tree converted to a different
(equivalent, differently numbered) Petri net on every call. Every net was
correct, which is why 66 tests passed on both; what it broke was everything
that compares one conversion to another. Fixed in `run.promenade.bpmn` 0.6.2.

## Limits

- Scoring runs against the most frequent **variants** (200 by default), not
  every case. That bound is what makes a run finish; what it leaves out is
  reported in the artifact.
- No `lt_dependency` and no inclusive choice: the tree language is the four
  classical operators, as in the paper.
- The search is not guaranteed to find the best tree, only never to lose the
  best one it has found. It is a heuristic, and says so.
