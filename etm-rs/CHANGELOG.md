# Changelog

## 0.1.0

First release. The Evolutionary Tree Miner, after Buijs, van Dongen &
van der Aalst (IEEE CEC 2012).

- One action: a genetic search over process trees, scored on replay fitness,
  precision, generalization and simplicity, with the weights as parameters.
- Reproducible from a seed; every generation's best and mean score is kept in
  the artifact, so a converged run and a truncated one can be told apart.
- Output is a plain `ProcessTree`, so the existing viewer and every existing
  conversion apply unchanged.

Built out of four other plugins' crates rather than new mathematics. Two of
them needed changes, both shipped separately:

- **`run.promenade.alignment` 0.4.0** — the alignment and replay algorithms
  moved into `crates/alignment-core` so a second caller can score a model
  without going through the host. No behaviour change; all 23 tests moved with
  the code.
- **`run.promenade.bpmn` 0.6.2** — the block-structuring pass was not
  deterministic, so the same tree converted to a different (equivalent) net on
  every call. Found by this plugin's reproducibility invariant.
