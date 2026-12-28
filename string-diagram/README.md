# String Diagrams

Two process-discovery algorithms on the same log give you two different
pictures. Whether they mean the same thing has, until now, had no
notation-independent answer: comparing traces throws away the concurrency the
notations exist to express, and comparing the drawings compares routing
devices — a place, a gateway, an operator node, a binding set — that the
behaviour never determined in the first place.

This plugin implements the answer from Lee, Tiňo and Styles, *String Diagrams
for Process Mining* ([arXiv:2609.20478](https://arxiv.org/abs/2609.20478)).
Every model reduces to its **signature**: the finite set of generator cospans,
one per activity per context, recording which activity hands which typed
object to which other activity — and nothing about what carried it. Equal
signatures certify the same structure; a contained signature certifies
contained behaviour.

## Using it

Select a model and run **Extract cospan signature**. Four artifact types work,
by one construction:

| Model | How it is read (paper §) |
|---|---|
| Object-Centric Petri Net | places are choices, silent transitions transparent routing, variable arcs leg constraints (§4.1) |
| Accepting Petri Net | the same, in the untyped specialisation (Corollary 4.1) |
| Process Tree | operator nodes are mediators; sequence, choice, parallel, inclusive choice, loop (§4.3) |
| BPMN | tasks are activities, gateways mediators, an inclusive gateway the choice over its parallel bindings (§4.4) |

Do that for both models, then select the two signatures and run **Compare
signatures**. Because both sides are signatures, the two models need not be in
the same notation — an OCPN and a BPMN diagram compare directly, which is the
whole point.

The report opens on a verdict in words:

- **equal** — the same structure, and the same traces (Theorem 6);
- **contained** — every trace of one is a trace of the other (Corollary 3.1),
  with each generator the larger model adds named in the table;
- **neither contains the other** — structurally different. Whether they
  nonetheless admit the same traces is a separate question this certificate
  does not answer, because structural equivalence is strictly finer than trace
  equivalence (Lemma 6.3).

Beside it: the generators, filtered to the differing ones by default, and the
typed-wire chart of the paper's Figure 20, with a cell for each ordered pair of
activities and a bar per typed object passing between them.

### Two things the verdict does not say

**It is not about a marking.** A signature is a property of the model, not of
an initial marking (Remark 5), and "the same traces" means the orderings the
signature's own diagrams admit. Two nets with the same signature can fire
different sequences from a particular initial marking without either being
wrong.

**Untyped and typed never match.** A typed wire and an untyped one are
different wires, so an OCPN signature can never equal a process-tree one. The
report says so rather than reporting a difference and letting you draw the
wrong conclusion.

## How it relates to the other comparison plugins

[OCPN Comparison](../ocpn-compare/) answers a different question: it
τ-abstracts two object-centric nets and reports their behavioural footprints
and a bounded reciprocal coverage — an approximation, per object type, with its
bounds printed. This plugin is convention-free and exact, is strictly finer
than any trace comparison, and works across notations; it says nothing about
how *much* two models overlap. They are complements, not alternatives.

## Scope

Covered: the four notations above, object types, object multiplicity via
variable arcs, silent routing, iteration, and inclusive choice up to twelve
branches (past which the 2^k − 1 binding explosion of Definition 22 is refused
rather than attempted).

Not covered, and refused by name rather than approximated: the `interleaving`
and `partialorder` process-tree operators, which are outside the paper's four
notations — §6.3 leaves partial-order-native notations open; a silent
transition that converts one object type into another, which the construction
exposes instead of hiding behind an invented boundary (Remark 7); and the
reverse direction, recovering a model from a signature, which the paper
develops only as far as stating what each reconstruction requires (§6.2).

### Size

A signature is stored as an artifact, and an artifact stops being stored past
about 2 MB — so a signature larger than that would read correctly in the
session that made it and come back empty after a reload. Activity labels and
object types are therefore interned into two tables that every leg names by
index, which takes a twenty-activity net's eight thousand generators from
3.4 MB of mostly repeated strings to under 0.7 MB. Past the limit even so, the
extraction refuses and says to use the projection; it does not hand back an
artifact that will quietly forget what it is.

A comparison report caps its row table — every differing generator up to 1500,
then a sample of the matching ones — and says how many it left out. The
verdict and the counts above the table are always over every generator.

A very wide object-centric net can have more contexts than are worth
materialising — an activity shared across *k* object types has a context for
every combination of its neighbours, so the count is exponential in *k*. The
full extraction refuses rather than hangs, and says so. The **typed arity
projection** resolution computes what stays small: how many objects of each
type each activity takes and returns, without recording which activities they
come from. It is labelled as a projection everywhere it appears, in the
signature and in any comparison that uses one, because it is not the
certificate Theorem 6 is about.

## Implementation, and its relation to `proc-posets`

The paper ships its own MIT-licensed implementation,
[`proc-posets`](https://github.com/AntonyRLee/proc-posets). This plugin does
not wrap it: it is not published to PyPI, so nothing here could install it, and
embedding a copy in the single Python file a Pyodide plugin gets would be worse
to read and worse to maintain than the ~600 lines the construction needs.
`proc-posets` is used instead as the **differential oracle** the invariant
suite runs against — see `check/reference/`, seven of its modules unmodified at
commit `0942adb`, never shipped in the package. On randomised object-centric
nets, Petri nets and process trees the two signatures must agree generator for
generator.

Four places they deliberately do not, each with an invariant of its own:

1. **BPMN start and end events are boundary**, per the instance-map table of
   §4.4. The reference reads them as ordinary activities, which means a BPMN
   diagram can never share a signature with the process tree it was converted
   from. The `boundaryEvents` parameter restores that reading; either way the
   events' generators are flagged and left out of a verdict, so the choice
   changes what a signature records rather than what a comparison concludes.
2. **Arc multiplicity is carried.** Definition 9 weights every edge and
   Definition 12 turns that into the leg-count constraint system; the
   reference's Petri-net path drops it, so two OCPNs differing only in a
   variable arc come out equal there. Promenade's OCPN payload records
   `variable` per arc, and here it reaches the generator as `n ≥ 0`.
3. **Two transitions sharing a label stay two nodes.** Remark 9 reads them as
   one activity's firing modes, which acquire one generator each; the
   reference keys its activity nodes by label, so the modes collapse into one
   node whose ports are then AND-combined — turning a choice between modes
   into a synchronisation of all of them.
4. **An oversize signature is an error**, not a silent downgrade to something
   coarser that still calls itself a certificate.

Everything else follows the reference's operational reading so that the
differential is meaningful: a cycle cut contributes the empty bundle, a
backward dead end is a zero-left origin rather than a boundary leg, and an
untyped step inherits the type nearest the endpoint.

## Checks

```bash
python3 check/run.py
```

The differential above, plus the paper's own theorems as executable statements
over randomised models: a signature is determined by the model and not by the
order its parts are listed in (Theorem 6(i)); an implicit place and a silent
one-in-one-out step leave it unchanged (Corollary 6.1); added routing can only
grow it (Corollary 3.1's premise); true concurrency and interleaved choice are
not certified equal (Lemma 6.3); the projection is exactly the full
signature's typed arities; every typed wire recorded is one the net really
has, checked by a reachability walk that knows nothing about the bundle algebra
it is auditing; and a signature of a realistically large net stays small enough
to store, with the refusal above it firing when it cannot. Each arm also asserts it tested a non-empty sample, so a
generator that stopped producing the shape a check is about fails rather than
passes vacuously.

There is deliberately no token game. A signature says nothing about an initial
marking, so replaying a marked net would test a claim the construction never
makes.

`package.sh` runs the suite and refuses to build if anything fails.

## Building

```bash
./package.sh
```

Stdlib-only Python and two dependency-free view scripts; no third-party
dependency, and nothing to compile.

## References

- Antony R. Lee, Peter Tiňo and Iain B. Styles (2026), *String Diagrams for
  Process Mining*, [arXiv:2609.20478](https://arxiv.org/abs/2609.20478).
- Wil van der Aalst and Alessandro Berti (2020), *Discovering object-centric
  Petri nets*, Fundamenta Informaticae 175(1–4).
- Brendan Fong and David Spivak (2019), *Hypergraph categories*, Journal of
  Pure and Applied Algebra 223(11) — the setting the construction works in.
- José Meseguer and Ugo Montanari (1990), *Petri nets are monoids*,
  Information and Computation 88(2) — where Petri nets first presented free
  symmetric monoidal categories.

## Licence

MIT. `check/reference/` holds unmodified MIT-licensed source from
`proc-posets`, used as a test oracle and not redistributed in the built
package; its licence and provenance are recorded in that directory.
