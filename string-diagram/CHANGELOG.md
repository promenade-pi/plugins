# Changelog

## 0.1.0 — 2026-09-21

First release. Implements the construction of Lee, Tiňo and Styles, *String
Diagrams for Process Mining* (arXiv:2609.20478).

- **Extract cospan signature** from an object-centric Petri net, an accepting
  Petri net, a process tree or a BPMN diagram. One construction, four instance
  maps: the model becomes an AND/OR graph, the graph is walked to its reach
  families and contexts, and each context yields one generator cospan. Places,
  gateways, operator nodes and silent transitions leave no trace, which is
  what makes the results comparable.
- **Compare signatures** — the equivalence certificate. Equal signatures
  certify the same structure and the same traces (Theorem 6); a contained
  signature certifies contained traces (Corollary 3.1) and the report names
  each generator the larger model adds. Both sides being signatures, the two
  models need not be in the same notation.
- Two views: the signature, with the typed-wire chart of Figure 20 and the
  generator inventory; and the certificate, opening on a verdict in words with
  the differing generators listed first.
- Variable arcs reach the generator as the leg constraint `n ≥ 0`, so two
  object-centric nets differing only in object multiplicity are not reported
  as the same model.
- A net with more contexts than are worth materialising is refused with the
  count and the alternative, rather than hung on. The typed-arity projection
  is that alternative, and is labelled a projection everywhere it appears —
  including in the report's headline, which says "the same typed arities"
  rather than "the same signature" when that is what was compared.
- Activity labels and object types are interned, so a signature of a real net
  is an artifact the host can actually store: a twenty-activity net with 8,820
  generators goes from 3.4 MB to 0.65 MB. Past the storage limit even so, the
  extraction refuses rather than producing an artifact that empties on reload.
- `check/run.py` gates packaging: a differential against the paper's own
  `proc-posets` on randomised models, plus Theorems 6(i), 6, Corollaries 6.1
  and 3.1 and Lemma 6.3 as executable invariants.
