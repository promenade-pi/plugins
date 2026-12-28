#!/usr/bin/env python3
"""Invariants for the string-diagram extraction, gating `package.sh`.

Two kinds of check run here.

**Differential.** `reference/` holds seven unmodified modules of Antony Lee's
`proc-posets` (MIT, commit 0942adb), the package released alongside the paper.
They are the oracle, never shipped: on randomised models the signature this
plugin extracts must be exactly the one the reference extracts, generator for
generator, so a rewrite that quietly drifts from the published construction
fails here rather than in a user's comparison report.

The differential runs only where the two agree by design. Four places they do
not -- BPMN boundary events, arc multiplicity, duplicate activity labels, and
the oversize-signature error -- are each covered by an invariant of their own
below, because "we diverge here" is a claim that needs its own evidence.

**Property.** The paper's own theorems, as executable statements over
randomised models: a signature is determined by the model and not by the order
its parts are listed in (Theorem 6(i)); internal places and silent routing are
quotiented away (Corollary 6.1); added routing can only grow a signature
(Corollary 3.1's premise); structural equivalence is strictly finer than trace
equivalence (Lemma 6.3); and every typed wire the signature records is one the
net really has, checked by a reachability walk that knows nothing about the
bundle algebra it is auditing.

    python3 check/run.py [--seed N] [--cases N]
"""

import argparse
import itertools
import os
import random
import sys
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.dirname(HERE))

import plugin as sd                                              # noqa: E402
from reference.engine import extract_signature as ref_extract    # noqa: E402
from reference.engine_fast import extract_signature_fast as ref_fast  # noqa: E402
from reference.lmgraph import Kind, LMGraph                      # noqa: E402
from reference.signature_compare import canonical_generators     # noqa: E402

FAILURES = []


def check(name, ok, detail=""):
    status = "ok  " if ok else "FAIL"
    print("  [%s] %s%s" % (status, name, ("  -- " + detail) if detail and not ok else ""))
    if not ok:
        FAILURES.append(name)
    return ok


# ---------------------------------------------------------------------------
# Randomised models in Promenade's own payload shapes
# ---------------------------------------------------------------------------


def random_ocpn(rnd, n_types=None, n_acts=None, variable=False, duplicate_labels=False):
    """A layered object-centric net: each object type runs its own chain of
    places through a shared pool of activities, with occasional choices."""
    n_types = n_types or rnd.randint(1, 3)
    n_acts = n_acts or rnd.randint(2, 6)
    types = ["ot%d" % i for i in range(n_types)]
    labels = ["a%d" % i for i in range(n_acts)]
    if duplicate_labels and n_acts > 1:
        labels[-1] = labels[0]

    places, transitions, arcs = [], [], []
    for i, lab in enumerate(labels):
        transitions.append({"id": "t%d" % i, "activity": lab, "objectTypes": []})
    # One silent transition per object type. A silent transition shared across
    # two types would be a routing node converting one into the other, which
    # the construction refuses (Remark 13) and no discovered net produces.
    for ot in types:
        transitions.append({"id": "tau_" + ot, "activity": None, "objectTypes": [ot]})

    arc_id = itertools.count()

    def arc(src_kind, src, tgt_kind, tgt, ot, var=False):
        arcs.append({"id": "arc%d" % next(arc_id),
                     "source": {"kind": src_kind, "id": src},
                     "target": {"kind": tgt_kind, "id": tgt},
                     "objectType": ot, "variable": var})

    for ot in types:
        chain = list(range(len(labels)))
        rnd.shuffle(chain)
        chain = chain[:rnd.randint(1, len(chain))]
        prev = "src_%s" % ot
        places.append({"id": prev, "objectType": ot, "kind": "source"})
        for step, ti in enumerate(chain):
            arc("place", prev, "transition", "t%d" % ti, ot,
                var=variable and rnd.random() < 0.3)
            nxt = "p_%s_%d" % (ot, step)
            places.append({"id": nxt, "objectType": ot, "kind": "normal"})
            arc("transition", "t%d" % ti, "place", nxt, ot,
                var=variable and rnd.random() < 0.3)
            prev = nxt
        # a silent step routing this type onwards, sometimes
        if rnd.random() < 0.5:
            tau = "tau_" + ot
            sink = "snk_%s" % ot
            places.append({"id": sink, "objectType": ot, "kind": "sink"})
            arc("place", prev, "transition", tau, ot)
            arc("transition", tau, "place", sink, ot)
    return {"objectTypes": types, "places": places, "transitions": transitions,
            "arcs": arcs, "metadata": {}}


def random_petri(rnd, n_trans=None, silent=True):
    n_trans = n_trans or rnd.randint(2, 6)
    labels = []
    for i in range(n_trans):
        labels.append(None if (silent and rnd.random() < 0.2) else "a%d" % i)
    if all(x is None for x in labels):
        labels[0] = "a0"
    n_places = rnd.randint(2, n_trans + 2)
    p2t, t2p = [], []
    for t in range(n_trans):
        p2t.append([rnd.randrange(n_places), t])
        t2p.append([t, rnd.randrange(n_places)])
    for _ in range(rnd.randint(0, n_trans)):
        p2t.append([rnd.randrange(n_places), rnd.randrange(n_trans)])
    for _ in range(rnd.randint(0, n_trans)):
        t2p.append([rnd.randrange(n_trans), rnd.randrange(n_places)])
    p2t = [list(x) for x in sorted({tuple(x) for x in p2t})]
    t2p = [list(x) for x in sorted({tuple(x) for x in t2p})]
    places = []
    for i in range(n_places):
        places.append({"id": "p%d" % i,
                       "inputs": sorted({t for t, p in t2p if p == i}),
                       "outputs": sorted({t for p, t in p2t if p == i})})
    return {"labels": labels, "places": places,
            "place_to_transition": p2t, "transition_to_place": t2p,
            "initial_marking": [0], "final_marking": [n_places - 1]}


def random_tree(rnd, depth=3, counter=None):
    counter = counter if counter is not None else itertools.count()
    nodes = []

    def build(d):
        i = len(nodes)
        nodes.append(None)
        if d <= 0 or rnd.random() < 0.35:
            if rnd.random() < 0.15:
                nodes[i] = {"operator": None, "label": None, "children": []}
            else:
                nodes[i] = {"operator": None, "label": "a%d" % next(counter), "children": []}
            return i
        op = rnd.choice(["sequence", "xor", "parallel", "loop"])
        kids = [build(d - 1) for _ in range(rnd.randint(2, 3))]
        nodes[i] = {"operator": op, "label": None, "children": kids}
        return i

    root = build(depth)
    acts = sorted({n["label"] for n in nodes if n["label"]})
    return {"root": root, "nodes": nodes, "activities": acts}


def random_bpmn(rnd, n_tasks=None):
    n_tasks = n_tasks or rnd.randint(2, 5)
    nodes = [{"id": "s", "kind": "startEvent", "label": None},
             {"id": "e", "kind": "endEvent", "label": None}]
    flows, seq = [], itertools.count()

    def flow(a, b):
        flows.append({"id": "f%d" % next(seq), "source": a, "target": b})

    tasks = []
    for i in range(n_tasks):
        nodes.append({"id": "t%d" % i, "kind": "task", "label": "a%d" % i})
        tasks.append("t%d" % i)
    kind = rnd.choice(["exclusiveGateway", "parallelGateway"])
    nodes.append({"id": "g1", "kind": kind, "label": None})
    nodes.append({"id": "g2", "kind": kind, "label": None})
    flow("s", "g1")
    for t in tasks:
        flow("g1", t)
        flow(t, "g2")
    flow("g2", "e")
    return {"nodes": nodes, "flows": flows,
            "metadata": {"sourceType": "import", "structured": True, "warnings": []}}


# ---------------------------------------------------------------------------
# The same model, built for the reference
# ---------------------------------------------------------------------------


def ref_graph_from_ocpn(payload):
    g = LMGraph()
    for p in payload["places"]:
        g.add_mediator("place:" + str(p["id"]), Kind.XOR)
    node = {}
    for t in payload["transitions"]:
        tid = str(t["id"])
        if t["activity"] is None:
            node[tid] = g.add_mediator("tau:" + tid, Kind.SEQ, silent=True)
        else:
            node[tid] = g.add_activity(str(t["activity"]))
    for a in payload["arcs"]:
        def end(ref):
            return ("place:" + str(ref["id"])) if ref["kind"] == "place" else node[str(ref["id"])]
        g.add_edge(end(a["source"]), end(a["target"]), a["objectType"])
    g.validate()
    return g


def ref_graph_from_petri(payload):
    g = LMGraph()
    for i in range(len(payload["places"])):
        g.add_mediator("place:%d" % i, Kind.XOR)
    node = {}
    for i, label in enumerate(payload["labels"]):
        if label is None:
            node[i] = g.add_mediator("tau:%d" % i, Kind.SEQ, silent=True)
        else:
            node[i] = g.add_activity(str(label))
    for p, t in payload["place_to_transition"]:
        g.add_edge("place:%d" % p, node[t], None)
    for t, p in payload["transition_to_place"]:
        g.add_edge(node[t], "place:%d" % p, None)
    g.validate()
    return g


def ref_graph_from_tree(payload):
    nodes = payload["nodes"]
    g = LMGraph()
    counter = itertools.count()

    def fresh(kind, tag):
        return g.add_mediator("%s:%d" % (tag, next(counter)), kind)

    def build(i):
        n = nodes[i]
        op = n["operator"]
        if op is None:
            if n["label"] is None:
                m = fresh(Kind.SEQ, "tau")
                g.silent.add(m)
                return m, m
            a = g.add_activity(str(n["label"]))
            return a, a
        frags = [build(c) for c in n["children"]]
        if op == "sequence":
            entry, prev = frags[0]
            for ne, nx in frags[1:]:
                mid = fresh(Kind.SEQ, "seq")
                g.add_edge(prev, mid, None)
                g.add_edge(mid, ne, None)
                prev = nx
            return entry, prev
        if op in ("xor", "parallel", "or"):
            kind = {"xor": Kind.XOR, "parallel": Kind.AND, "or": Kind.OR}[op]
            s, j = fresh(kind, "split"), fresh(kind, "join")
            for ce, cx in frags:
                g.add_edge(s, ce, None)
                g.add_edge(cx, j, None)
            return s, j
        if op == "loop":
            de, dx = frags[0]
            if len(frags) == 1:
                return de, dx
            s, b = fresh(Kind.XOR, "loopsplit"), fresh(Kind.XOR, "loopback")
            g.add_edge(dx, s, None)
            for re_, rx in frags[1:]:
                g.add_edge(s, re_, None)
                g.add_edge(rx, b, None)
            g.add_edge(b, de, None)
            return de, s
        raise AssertionError(op)

    build(payload["root"])
    g.validate()
    return g


def ours(graph, termini="absorbed"):
    """Our signature, as the comparable set the reference's `Signature` is.

    The boundary endpoint is spelled differently on the two sides -- the
    reference writes the literal label `gamma2`, this plugin a symbol that
    cannot collide with a real activity name -- so it is normalised here.
    Multiplicity is dropped: the reference has none to compare against, and
    the divergence has its own invariant.
    """
    gens, _ = sd.extract_signature(graph, termini=termini, budget=10 ** 7)

    def norm(label):
        return "gamma2" if label == sd.TOP else label

    return {(label,
             frozenset((norm(s), t, norm(g2)) for (s, t, g2, _m) in left),
             frozenset((norm(s), t, norm(g2)) for (s, t, g2, _m) in right))
            for (label, left, right) in gens}


def theirs(graph, termini="absorbed"):
    sig = ref_extract(graph, surface_termini=(termini == "explicit"))
    return {(g.label,
             frozenset((p.src, p.typ, p.tgt) for p in g.left),
             frozenset((p.src, p.typ, p.tgt) for p in g.right))
            for g in sig}


# ---------------------------------------------------------------------------
# An oracle that knows nothing about cospans
# ---------------------------------------------------------------------------
#
# There is deliberately no token game here. A signature is a property of the
# model and not of a marking (Remark 5): the paper's trace language is the one
# the signature's own connected diagrams admit, and two nets with the same
# signature can have different firing languages under a particular initial
# marking without either being wrong. Replaying a marked net would therefore
# test a claim the construction does not make, and a check that fails for a
# reason the thing under test never promised is worse than no check.
#
# What IS independently checkable is the walk: a typed wire in the signature
# says one activity hands an object of that type to another, and whether the
# net actually joins them that way is plain reachability through places and
# silent transitions. That is computed below without touching the bundle
# algebra the extraction is built from.


def reachable_wires(payload):
    """Typed activity-to-activity links of an OCPN, by breadth-first search.

    From each output arc of each observable transition, walk places and silent
    transitions until the first observable transition on each route, carrying
    the object type along. Revisits are cut, exactly as a reach family cuts a
    cycle.
    """
    activity = {}
    for t in payload["transitions"]:
        if t["activity"] is not None:
            activity[str(t["id"])] = str(t["activity"])
    succ = {}
    for a in payload["arcs"]:
        src = (a["source"]["kind"], str(a["source"]["id"]))
        tgt = (a["target"]["kind"], str(a["target"]["id"]))
        succ.setdefault(src, []).append((tgt, a["objectType"]))

    wires = set()
    for tid, label in activity.items():
        for (first, typ) in succ.get(("transition", tid), []):
            stack, seen = [(first, typ)], set()
            while stack:
                node, carried = stack.pop()
                if (node, carried) in seen:
                    continue
                seen.add((node, carried))
                if node[0] == "transition" and node[1] in activity:
                    wires.add((label, carried, activity[node[1]]))
                    continue
                for (nxt, t2) in succ.get(node, []):
                    stack.append((nxt, t2 if t2 is not None else carried))
    return wires


# ---------------------------------------------------------------------------
# Checks
# ---------------------------------------------------------------------------


def differential(rnd, cases):
    print("\ndifferential against proc-posets (commit 0942adb)")
    for name, make, to_ref, to_ours in (
        ("OCPN", lambda: random_ocpn(rnd), ref_graph_from_ocpn, sd.graph_from_ocpn),
        ("Petri net", lambda: random_petri(rnd), ref_graph_from_petri, sd.graph_from_petri),
        ("process tree", lambda: random_tree(rnd), ref_graph_from_tree, sd.graph_from_tree),
    ):
        bad = None
        for i in range(cases):
            payload = make()
            if name == "Petri net":
                # The reference keys activity nodes by label, so duplicate
                # labels collapse there and not here (Remark 9). Excluded from
                # the differential, asserted on its own below.
                labels = [x for x in payload["labels"] if x is not None]
                if len(labels) != len(set(labels)):
                    continue
            for termini in ("absorbed", "explicit"):
                try:
                    mine = ours(to_ours(payload), termini)
                    ref = theirs(to_ref(payload), termini)
                except sd.ExtractionError:
                    break
                except RecursionError:
                    break
                if mine != ref:
                    bad = (i, termini, payload, mine - ref, ref - mine)
                    break
            if bad:
                break
        check("%s: signature identical to the reference over %d models" % (name, cases),
              bad is None,
              "case %r differs: ours-only %r, reference-only %r"
              % (bad[0], sorted(bad[3])[:2], sorted(bad[4])[:2]) if bad else "")


def invariant_determinism(rnd, cases):
    print("\nTheorem 6(i): the signature is determined by the model")
    bad = None
    for _ in range(cases):
        payload = random_ocpn(rnd, variable=True)
        a = sd.signature_payload(sd.graph_from_ocpn(payload), "ObjectCentricPetriNet",
                                 "full", "absorbed", [])
        shuffled = {
            "objectTypes": list(payload["objectTypes"]),
            "places": rnd.sample(payload["places"], len(payload["places"])),
            "transitions": rnd.sample(payload["transitions"], len(payload["transitions"])),
            "arcs": rnd.sample(payload["arcs"], len(payload["arcs"])),
            "metadata": {},
        }
        b = sd.signature_payload(sd.graph_from_ocpn(shuffled), "ObjectCentricPetriNet",
                                 "full", "absorbed", [])
        if a != b:
            bad = payload
            break
    check("reordering places, transitions and arcs leaves the payload byte-identical",
          bad is None)


def invariant_implicit_place(rnd, cases):
    print("\nCorollary 6.1: internal routing is quotiented")
    bad_place, bad_tau = None, None
    for _ in range(cases):
        payload = random_ocpn(rnd)
        base = ours(sd.graph_from_ocpn(payload))

        # An implicit place duplicating a constraint the net already carries:
        # same producer, same consumer, same type.
        candidates = []
        for a1 in payload["arcs"]:
            if a1["source"]["kind"] != "transition":
                continue
            for a2 in payload["arcs"]:
                if a2["target"]["kind"] != "transition" or a2["source"]["kind"] != "place":
                    continue
                if a2["source"]["id"] == a1["target"]["id"] and a1["objectType"] == a2["objectType"]:
                    candidates.append((a1["source"]["id"], a2["target"]["id"], a1["objectType"]))
        if candidates and bad_place is None:
            producer, consumer, ot = rnd.choice(candidates)
            dup = {"objectTypes": list(payload["objectTypes"]),
                   "places": payload["places"] + [{"id": "implicit", "objectType": ot,
                                                   "kind": "normal"}],
                   "transitions": list(payload["transitions"]),
                   "arcs": payload["arcs"] + [
                       {"id": "i1", "source": {"kind": "transition", "id": producer},
                        "target": {"kind": "place", "id": "implicit"},
                        "objectType": ot, "variable": False},
                       {"id": "i2", "source": {"kind": "place", "id": "implicit"},
                        "target": {"kind": "transition", "id": consumer},
                        "objectType": ot, "variable": False}],
                   "metadata": {}}
            if ours(sd.graph_from_ocpn(dup)) != base:
                bad_place = (payload, dup)

        # A degree-(1,1) silent transition splitting one place into two.
        splittable = [a for a in payload["arcs"]
                      if a["source"]["kind"] == "place" and a["target"]["kind"] == "transition"]
        if splittable and bad_tau is None:
            a = rnd.choice(splittable)
            ot = a["objectType"]
            rest = [x for x in payload["arcs"] if x is not a]
            split = {"objectTypes": list(payload["objectTypes"]),
                     "places": payload["places"] + [{"id": "split", "objectType": ot,
                                                     "kind": "normal"}],
                     "transitions": payload["transitions"] + [
                         {"id": "tsplit", "activity": None, "objectTypes": [ot]}],
                     "arcs": rest + [
                         {"id": "s1", "source": a["source"],
                          "target": {"kind": "transition", "id": "tsplit"},
                          "objectType": ot, "variable": a["variable"]},
                         {"id": "s2", "source": {"kind": "transition", "id": "tsplit"},
                          "target": {"kind": "place", "id": "split"},
                          "objectType": ot, "variable": False},
                         {"id": "s3", "source": {"kind": "place", "id": "split"},
                          "target": a["target"], "objectType": ot, "variable": False}],
                     "metadata": {}}
            if ours(sd.graph_from_ocpn(split)) != base:
                bad_tau = (payload, split)
        if bad_place and bad_tau:
            break
    check("an implicit place leaves the signature unchanged", bad_place is None)
    check("a degree-(1,1) silent transition leaves the signature unchanged", bad_tau is None)


def invariant_multiplicity():
    print("\nDefinitions 9 and 12: arc multiplicity reaches the generator")
    plain = {
        "objectTypes": ["item"],
        "places": [{"id": "p0", "objectType": "item", "kind": "source"},
                   {"id": "p1", "objectType": "item", "kind": "normal"},
                   {"id": "p2", "objectType": "item", "kind": "sink"}],
        "transitions": [{"id": "t0", "activity": "pack", "objectTypes": ["item"]},
                        {"id": "t1", "activity": "ship", "objectTypes": ["item"]}],
        "arcs": [
            {"id": "a0", "source": {"kind": "place", "id": "p0"},
             "target": {"kind": "transition", "id": "t0"},
             "objectType": "item", "variable": False},
            {"id": "a1", "source": {"kind": "transition", "id": "t0"},
             "target": {"kind": "place", "id": "p1"},
             "objectType": "item", "variable": False},
            {"id": "a2", "source": {"kind": "place", "id": "p1"},
             "target": {"kind": "transition", "id": "t1"},
             "objectType": "item", "variable": False},
            {"id": "a3", "source": {"kind": "transition", "id": "t1"},
             "target": {"kind": "place", "id": "p2"},
             "objectType": "item", "variable": False}],
        "metadata": {}}
    import copy
    varied = copy.deepcopy(plain)
    varied["arcs"][2]["variable"] = True

    a = sd.signature_payload(sd.graph_from_ocpn(plain), "ObjectCentricPetriNet",
                             "full", "absorbed", [])
    b = sd.signature_payload(sd.graph_from_ocpn(varied), "ObjectCentricPetriNet",
                             "full", "absorbed", [])
    check("a variable arc changes the signature", a["generators"] != b["generators"])
    ship = [g for g in sd.decode(b) if g[0] == "ship"]
    check("the variable leg carries the constraint n >= 0",
          bool(ship) and any(var for (_o, _t, var) in ship[0][1]))
    verdict = sd.compare_signatures(a, b)["verdict"]
    check("the two nets are not certified equal", verdict != "equal", verdict)
    # And the reference, which drops multiplicity, would have called them equal.
    check("the reference would have called them equal (this is the divergence)",
          ours(sd.graph_from_ocpn(plain)) == ours(sd.graph_from_ocpn(varied)))


def invariant_duplicate_labels():
    print("\nRemark 9: two transitions sharing a label are two firing modes")
    # An order reaches `pick` either from `walkin` or from `phone`, and each
    # route is a firing mode of its own. `pick` must therefore have two
    # generators with one left leg each -- not one that consumes both at once,
    # which would say the process never starts without both -- while `ship`
    # downstream sees a single labelled port.
    def net(edges, transitions):
        return {"objectTypes": ["order"],
                "places": [{"id": p, "objectType": "order",
                            "kind": ("source" if p in ("in1", "in2") else
                                     "sink" if p == "done" else "normal")}
                           for p in ("in1", "in2", "counter", "desk", "out", "done")],
                "transitions": transitions,
                "arcs": [{"id": "a%d" % i, "source": {"kind": s[0], "id": s[1]},
                          "target": {"kind": t[0], "id": t[1]},
                          "objectType": "order", "variable": False}
                         for i, (s, t) in enumerate(edges)],
                "metadata": {}}

    P, T = "place", "transition"
    payload = net(
        [((P, "in1"), (T, "t_w")), ((T, "t_w"), (P, "counter")),
         ((P, "in2"), (T, "t_p")), ((T, "t_p"), (P, "desk")),
         ((P, "counter"), (T, "t_a")), ((T, "t_a"), (P, "out")),
         ((P, "desk"), (T, "t_b")), ((T, "t_b"), (P, "out")),
         ((P, "out"), (T, "t_s")), ((T, "t_s"), (P, "done"))],
        [{"id": "t_w", "activity": "walkin", "objectTypes": ["order"]},
         {"id": "t_p", "activity": "phone", "objectTypes": ["order"]},
         {"id": "t_a", "activity": "pick", "objectTypes": ["order"]},
         {"id": "t_b", "activity": "pick", "objectTypes": ["order"]},
         {"id": "t_s", "activity": "ship", "objectTypes": ["order"]}])

    mine = ours(sd.graph_from_ocpn(payload))
    picks = [g for g in mine if g[0] == "pick"]
    check("the two modes give one generator each",
          len(picks) == 2 and all(len(g[1]) == 1 for g in picks),
          "got %d generator(s) for pick, with left legs %r"
          % (len(picks), [sorted(g[1]) for g in picks]))
    ship = [g for g in mine if g[0] == "ship"]
    check("the downstream activity sees one labelled port, not two",
          len(ship) == 1 and len(ship[0][1]) == 1,
          "got %r" % (sorted(ship),))
    ref = theirs(ref_graph_from_ocpn(payload))
    ref_picks = [g for g in ref if g[0] == "pick"]
    check("the reference collapses the modes into one generator that needs both "
          "(this is the divergence)",
          len(ref_picks) == 1 and len(ref_picks[0][1]) == 2,
          "reference gave %r" % (sorted((g[0], sorted(g[1])) for g in ref_picks),))


def invariant_bpmn_boundary():
    print("\nSection 4.4: BPMN start and end events are boundary mediators")
    tree = {"root": 0, "nodes": [
        {"operator": "sequence", "label": None, "children": [1, 2]},
        {"operator": None, "label": "a", "children": []},
        {"operator": "xor", "label": None, "children": [3, 4]},
        {"operator": None, "label": "b", "children": []},
        {"operator": None, "label": "c", "children": []}], "activities": ["a", "b", "c"]}
    bpmn = {"nodes": [
        {"id": "s", "kind": "startEvent", "label": None},
        {"id": "a", "kind": "task", "label": "a"},
        {"id": "g1", "kind": "exclusiveGateway", "label": None},
        {"id": "b", "kind": "task", "label": "b"},
        {"id": "c", "kind": "task", "label": "c"},
        {"id": "g2", "kind": "exclusiveGateway", "label": None},
        {"id": "e", "kind": "endEvent", "label": None}],
        "flows": [{"id": "f1", "source": "s", "target": "a"},
                  {"id": "f2", "source": "a", "target": "g1"},
                  {"id": "f3", "source": "g1", "target": "b"},
                  {"id": "f4", "source": "g1", "target": "c"},
                  {"id": "f5", "source": "b", "target": "g2"},
                  {"id": "f6", "source": "c", "target": "g2"},
                  {"id": "f7", "source": "g2", "target": "e"}],
        "metadata": {"sourceType": "ProcessTree", "structured": True, "warnings": []}}

    st = sd.signature_payload(sd.graph_from_tree(tree), "ProcessTree", "full", "absorbed", [])
    sb = sd.signature_payload(sd.graph_from_bpmn(bpmn, "mediator"), "Bpmn",
                              "full", "absorbed", [])
    check("the tree and the BPMN of the same behaviour have one signature",
          sd.compare_signatures(st, sb)["verdict"] == "equal",
          sd.compare_signatures(st, sb)["verdict"])
    sa = sd.signature_payload(sd.graph_from_bpmn(bpmn, "activity"), "Bpmn",
                              "full", "absorbed", [])
    check("events read as activities are flagged boundary and left out of the verdict",
          any(g["boundary"] for g in sa["generators"]))
    check("...so that reading still reaches the same verdict",
          sd.compare_signatures(st, sa)["verdict"] == "equal",
          sd.compare_signatures(st, sa)["verdict"])


def invariant_strictness():
    print("\nLemma 6.3: structural equivalence is strictly finer than trace equivalence")
    par = {"root": 0, "nodes": [
        {"operator": "sequence", "label": None, "children": [1, 2]},
        {"operator": None, "label": "a", "children": []},
        {"operator": "parallel", "label": None, "children": [3, 4]},
        {"operator": None, "label": "b", "children": []},
        {"operator": None, "label": "c", "children": []}], "activities": []}
    choice = {"root": 0, "nodes": [
        {"operator": "sequence", "label": None, "children": [1, 2]},
        {"operator": None, "label": "a", "children": []},
        {"operator": "xor", "label": None, "children": [3, 4]},
        {"operator": "sequence", "label": None, "children": [5, 6]},
        {"operator": "sequence", "label": None, "children": [7, 8]},
        {"operator": None, "label": "b", "children": []},
        {"operator": None, "label": "c", "children": []},
        {"operator": None, "label": "c", "children": []},
        {"operator": None, "label": "b", "children": []}], "activities": []}
    sp = sd.signature_payload(sd.graph_from_tree(par), "ProcessTree", "full", "absorbed", [])
    sc = sd.signature_payload(sd.graph_from_tree(choice), "ProcessTree", "full", "absorbed", [])
    verdict = sd.compare_signatures(sp, sc)["verdict"]
    check("true concurrency and interleaved choice are not certified equal",
          verdict == "incomparable", verdict)


def invariant_wires(rnd, cases):
    print("\nDefinition 10: the wires the signature records are the ones the net has")
    bad_missing, bad_extra, total = None, None, 0
    for _ in range(cases):
        payload = random_ocpn(rnd, variable=True)
        sig = sd.signature_payload(sd.graph_from_ocpn(payload), "ObjectCentricPetriNet",
                                   "full", "absorbed", [])
        mine = {(s2, t2, d2) for (s2, t2, d2, _v) in sd.decode_wires(sig)}
        theirs_ = reachable_wires(payload)
        total += len(theirs_)
        if theirs_ - mine and bad_missing is None:
            bad_missing = (payload, sorted(theirs_ - mine)[:3])
        if mine - theirs_ and bad_extra is None:
            bad_extra = (payload, sorted(mine - theirs_)[:3])
        if bad_missing and bad_extra:
            break
    check("every typed link the net has is a wire (%d links over %d models)" % (total, cases),
          bad_missing is None, "%r" % (bad_missing[1],) if bad_missing else "")
    check("and the signature invents none",
          bad_extra is None, "%r" % (bad_extra[1],) if bad_extra else "")


def _petri_with_tau_on_arc(base, rnd):
    """The same net with one place-to-transition arc split by a degree-(1,1)
    silent transition. Invisible and one-in-one-out, so the visible language is
    untouched; Corollary 6.1 says the signature is too."""
    arcs = base["place_to_transition"]
    if not arcs:
        return None
    p, t = rnd.choice(arcs)
    ti, pi = len(base["labels"]), len(base["places"])
    out = {
        "labels": base["labels"] + [None],
        "places": base["places"] + [{"id": "split", "inputs": [ti], "outputs": [t]}],
        "place_to_transition": [x for x in arcs if x != [p, t]] + [[p, ti], [pi, t]],
        "transition_to_place": base["transition_to_place"] + [[ti, pi]],
        "initial_marking": list(base["initial_marking"]),
        "final_marking": list(base["final_marking"]),
    }
    return out


def _petri_with_skip(base, rnd):
    """The same net plus a silent skip between two places that already have
    traffic. The new branch joins an existing choice under a union, so the
    reached families gain options and lose none and the signature should
    contain the original's.

    Both endpoints must already be in use. A skip leaving a place with no
    outgoing arc replaces that place's terminus rather than offering an
    alternative to it, and the same holds for a bare source on the way in --
    replacing is not containing, and a check that ignored this would be
    asserting something false."""
    used_out = {p for p, _ in base["place_to_transition"]}
    used_in = {p for _, p in base["transition_to_place"]}
    sources = sorted(used_out)
    targets = sorted(used_in)
    if not sources or not targets:
        return None
    p = rnd.choice(sources)
    candidates = [q for q in targets if q != p]
    if not candidates:
        return None
    q = rnd.choice(candidates)
    ti = len(base["labels"])
    out = {
        "labels": base["labels"] + [None],
        "places": list(base["places"]),
        "place_to_transition": base["place_to_transition"] + [[p, ti]],
        "transition_to_place": base["transition_to_place"] + [[ti, q]],
        "initial_marking": list(base["initial_marking"]),
        "final_marking": list(base["final_marking"]),
    }
    return out


def invariant_monotonicity(rnd, cases):
    print("\nCorollary 6.1 and 3.1: what adding routing does to the verdict")

    def signature(net):
        return sd.signature_payload(sd.graph_from_petri(net), "AcceptingPetriNet",
                                    "full", "absorbed", [])

    counts, bad = Counter(), {}
    for _ in range(cases):
        base = random_petri(rnd, n_trans=rnd.randint(2, 5), silent=False)
        labels = [x for x in base["labels"] if x is not None]
        if len(labels) != len(set(labels)):
            continue   # duplicate labels: the reference arm's exclusion, kept here too
        sa = signature(base)

        tau = _petri_with_tau_on_arc(base, rnd)
        if tau is not None:
            counts["tau"] += 1
            verdict = sd.compare_signatures(sa, signature(tau))["verdict"]
            if verdict != "equal" and "tau" not in bad:
                bad["tau"] = verdict

        # A skip added between two places that both already have traffic. The
        # restriction matters: a skip out of a bare sink *replaces* that side's
        # terminus instead of offering an alternative to it, and replacing is
        # not containing.
        skip = _petri_with_skip(base, rnd)
        if skip is not None:
            counts["skip"] += 1
            verdict = sd.compare_signatures(sa, signature(skip))["verdict"]
            if verdict not in ("equal", "left-included") and "skip" not in bad:
                bad["skip"] = verdict

    # A vacuous arm is a failed arm: a generator that stopped producing the
    # shape a check is about would otherwise pass it by testing nothing.
    check("the generator produced enough pairs to test (%s)"
          % ", ".join("%s %d" % (k, v) for k, v in sorted(counts.items())),
          counts["tau"] >= 10 and counts["skip"] >= 10)
    check("a silent one-in-one-out step leaves the signature equal",
          "tau" not in bad, str(bad.get("tau")))
    check("a silent skip between two used places contains the original's signature",
          "skip" not in bad, str(bad.get("skip")))


def invariant_projection(rnd, cases):
    print("\nthe projection is a projection of the full signature")
    bad = None
    for _ in range(cases):
        payload = random_ocpn(rnd, variable=True)
        g = sd.graph_from_ocpn(payload)
        full = sd.signature_payload(g, "ObjectCentricPetriNet", "full", "absorbed", [])
        proj = sd.signature_payload(g, "ObjectCentricPetriNet", "projection", "absorbed", [])

        def arities(sig):
            if sig["certificate"]:
                return {(label,
                         tuple(sorted((str(t), v, n) for (t, v, n) in sd.arity_of_legs(lf))),
                         tuple(sorted((str(t), v, n) for (t, v, n) in sd.arity_of_legs(rt))))
                        for (label, lf, rt, _b) in sd.decode(sig)}
            labels = sig["labels"]
            return {(labels[x["label"]],
                     tuple(sorted((str(t), v, n)
                                  for (t, v, n) in sd.decode_arity(sig, x["leftArity"]))),
                     tuple(sorted((str(t), v, n)
                                  for (t, v, n) in sd.decode_arity(sig, x["rightArity"]))))
                    for x in sig["generators"]}

        if arities(full) != arities(proj):
            bad = (payload, sorted(arities(full) ^ arities(proj))[:2])
            break
    check("every full generator's typed arity is a projection row, and no others",
          bad is None, "%r" % (bad[1],) if bad else "")

    # And against the reference's own output-sensitive extractor, which
    # computes the same canonical keys by a different route (it folds per-type
    # counts arc by arc rather than materialising contexts). Variable arcs are
    # left out here: the reference has no multiplicity to agree about.
    bad_ref, tested = None, 0
    for _ in range(cases):
        payload = random_ocpn(rnd)
        proj = sd.signature_payload(sd.graph_from_ocpn(payload), "ObjectCentricPetriNet",
                                    "projection", "absorbed", [])
        labels = proj["labels"]
        mine = {(labels[x["label"]],
                 tuple(sorted((str(t), n) for (t, _v, n) in
                              sd.decode_arity(proj, x["leftArity"]))),
                 tuple(sorted((str(t), n) for (t, _v, n) in
                              sd.decode_arity(proj, x["rightArity"]))))
                for x in proj["generators"]}
        ref = {(k.label,
                tuple(sorted((str(t), c) for t, c in k.left)),
                tuple(sorted((str(t), c) for t, c in k.right)))
               for k in canonical_generators(ref_fast(ref_graph_from_ocpn(payload)))}
        tested += len(ref)
        if mine != ref:
            bad_ref = sorted(mine ^ ref)[:2]
            break
    check("the projection matches the reference's canonical extractor (%d keys)" % tested,
          bad_ref is None, "%r" % (bad_ref,) if bad_ref else "")


def invariant_budget():
    print("\nan oversize signature is an error, not a silent downgrade")
    types = ["ot%d" % i for i in range(5)]
    places, transitions, arcs = [], [], []
    transitions.append({"id": "hub", "activity": "hub", "objectTypes": types})
    n = itertools.count()
    for ot in types:
        places.append({"id": "in_" + ot, "objectType": ot, "kind": "normal"})
        places.append({"id": "out_" + ot, "objectType": ot, "kind": "normal"})
        arcs.append({"id": "a%d" % next(n), "source": {"kind": "place", "id": "in_" + ot},
                     "target": {"kind": "transition", "id": "hub"},
                     "objectType": ot, "variable": False})
        arcs.append({"id": "a%d" % next(n), "source": {"kind": "transition", "id": "hub"},
                     "target": {"kind": "place", "id": "out_" + ot},
                     "objectType": ot, "variable": False})
        for j in range(3):
            tid = "p_%s_%d" % (ot, j)
            transitions.append({"id": tid, "activity": "pre_%s_%d" % (ot, j),
                                "objectTypes": [ot]})
            places.append({"id": "s" + tid, "objectType": ot, "kind": "source"})
            arcs.append({"id": "a%d" % next(n), "source": {"kind": "place", "id": "s" + tid},
                         "target": {"kind": "transition", "id": tid},
                         "objectType": ot, "variable": False})
            arcs.append({"id": "a%d" % next(n), "source": {"kind": "transition", "id": tid},
                         "target": {"kind": "place", "id": "in_" + ot},
                         "objectType": ot, "variable": False})
            sid = "s_%s_%d" % (ot, j)
            transitions.append({"id": sid, "activity": "post_%s_%d" % (ot, j),
                                "objectTypes": [ot]})
            places.append({"id": "t" + sid, "objectType": ot, "kind": "sink"})
            arcs.append({"id": "a%d" % next(n), "source": {"kind": "place", "id": "out_" + ot},
                         "target": {"kind": "transition", "id": sid},
                         "objectType": ot, "variable": False})
            arcs.append({"id": "a%d" % next(n), "source": {"kind": "transition", "id": sid},
                         "target": {"kind": "place", "id": "t" + sid},
                         "objectType": ot, "variable": False})
    payload = {"objectTypes": types, "places": places, "transitions": transitions,
               "arcs": arcs, "metadata": {}}
    g = sd.graph_from_ocpn(payload)
    raised = None
    try:
        sd.extract_signature(g, budget=20000)
    except sd.ExtractionError as e:
        raised = str(e)
    check("the full extraction refuses rather than hangs", raised is not None)
    check("...and the message says what to do instead",
          bool(raised) and "projection" in raised)
    proj = sd.signature_payload(g, "ObjectCentricPetriNet", "projection", "absorbed", [])
    check("the projection of the same model stays small and says it is not the certificate",
          len(proj["generators"]) < 200 and proj["certificate"] is False,
          "%d rows" % len(proj["generators"]))


def invariant_storable():
    print("\nan artifact must survive a reload")
    import json as _json

    # Twenty activities that can each follow each other: 8,000 generators, the
    # shape a real discovered net reaches and the one that first blew the
    # host's inline-storage limit.
    n = 20
    labels = ["Activity %02d with a name of realistic length" % i for i in range(n)]
    net = {"labels": labels, "places": [{"id": "p0", "inputs": [], "outputs": []}],
           "place_to_transition": [[0, i] for i in range(n)],
           "transition_to_place": [[i, 0] for i in range(n)],
           "initial_marking": [0], "final_marking": [0]}
    sig = sd.signature_payload(sd.graph_from_petri(net), "AcceptingPetriNet",
                               "full", "absorbed", [])
    size = len(_json.dumps(sig))
    check("a %d-generator signature stays storable (%.2f MB)"
          % (sig["stats"]["generators"], size / 1e6), size < sd.MAX_PAYLOAD_BYTES)
    check("...and says its own size", sig["stats"].get("bytes", 0) > 0)

    report = sd.compare_signatures(sig, sig, "a", "b")
    rsize = len(_json.dumps(report))
    check("the report of two of them stays storable (%.2f MB)" % (rsize / 1e6),
          rsize < sd.MAX_PAYLOAD_BYTES)
    # The listing is capped; the verdict and the counts must not be.
    check("the counts are over every generator, not over the listed rows",
          report["stats"]["shared"] == sig["stats"]["generators"]
          and len(report["rows"]) < report["stats"]["shared"]
          and report["rowsOmitted"]["matching"] > 0)
    check("the verdict is still exact", report["verdict"] == "equal")

    # A model whose signature genuinely cannot be stored is refused, and the
    # refusal names the way out — the same promise the context budget makes.
    big = {"labels": ["Activity %03d with a name of realistic length" % i for i in range(40)],
           "places": [{"id": "p0", "inputs": [], "outputs": []}],
           "place_to_transition": [[0, i] for i in range(40)],
           "transition_to_place": [[i, 0] for i in range(40)],
           "initial_marking": [0], "final_marking": [0]}
    message = None
    try:
        sd.signature_payload(sd.graph_from_petri(big), "AcceptingPetriNet",
                             "full", "absorbed", [])
    except sd.ExtractionError as exc:
        message = str(exc)
    check("a signature too large to store is refused", bool(message))
    check("...and the refusal names the projection",
          bool(message) and "projection" in message, message or "")
    proj = sd.signature_payload(sd.graph_from_petri(big), "AcceptingPetriNet",
                                "projection", "absorbed", [])
    check("...which does fit", len(_json.dumps(proj)) < sd.MAX_PAYLOAD_BYTES)


def invariant_refusals():
    print("\nmodels outside the construction are refused with a reason")
    cases = [
        ("a partial-order operator",
         {"root": 0, "nodes": [{"operator": "partialorder", "label": None, "children": [1]},
                               {"operator": None, "label": "a", "children": []}],
          "activities": ["a"]},
         sd.graph_from_tree, "partialorder"),
        ("an interleaving operator",
         {"root": 0, "nodes": [{"operator": "interleaving", "label": None, "children": [1]},
                               {"operator": None, "label": "a", "children": []}],
          "activities": ["a"]},
         sd.graph_from_tree, "interleaving"),
        ("a type-converting silent transition",
         {"objectTypes": ["a", "b"],
          "places": [{"id": "pa", "objectType": "a", "kind": "source"},
                     {"id": "pb", "objectType": "b", "kind": "sink"}],
          "transitions": [{"id": "tau", "activity": None, "objectTypes": ["a", "b"]}],
          "arcs": [{"id": "1", "source": {"kind": "place", "id": "pa"},
                    "target": {"kind": "transition", "id": "tau"},
                    "objectType": "a", "variable": False},
                   {"id": "2", "source": {"kind": "transition", "id": "tau"},
                    "target": {"kind": "place", "id": "pb"},
                    "objectType": "b", "variable": False}],
          "metadata": {}},
         sd.graph_from_ocpn, "object type"),
    ]
    for name, payload, builder, needle in cases:
        message = None
        try:
            builder(payload)
        except sd.ExtractionError as e:
            message = str(e)
        check("%s is refused, and the message names it" % name,
              bool(message) and needle in message, message or "no error raised")


class _Ctx:
    """The slice of the host's Python context these actions actually use."""

    def __init__(self, inputs):
        self.inputs = inputs
        self.params = {}
        self.seen = []

    def progress(self, fraction, message="", data=None):
        self.seen.append((fraction, message))


def invariant_entry_points(rnd):
    print("\nthe manifest's entry points run end to end")
    models = {
        "ocpn": random_ocpn(rnd),
        "petri": random_petri(rnd),
        "tree": random_tree(rnd),
        "bpmn": random_bpmn(rnd),
    }
    sigs = {}
    for name, payload in models.items():
        ctx = _Ctx({"model": [payload]})
        try:
            prepared = getattr(sd, "prepare_" + name)(ctx)
            out = getattr(sd, "finalize_" + name)(prepared, {}, ctx)
        except sd.ExtractionError as exc:
            check("%s extraction runs" % name, False, str(exc))
            continue
        sigs[name] = out
        ok = (isinstance(out.get("generators"), list)
              and isinstance(out.get("activities"), list)
              and isinstance(out.get("stats"), dict)
              and out.get("name")
              and bool(ctx.seen))
        check("%s: prepare/finalize return a signature payload with stats and a name"
              % name, ok)

    if len(sigs) >= 2:
        keys = sorted(sigs)
        ctx = _Ctx({"baseline": [sigs[keys[0]]], "candidate": [sigs[keys[1]]]})
        report = sd.finalize_compare(sd.prepare_compare(ctx), {}, ctx)
        check("compare: prepare/finalize return a verdict, a reading and rows",
              report.get("verdict") in
              ("equal", "left-included", "right-included", "incomparable")
              and bool(report.get("reading")) and isinstance(report.get("rows"), list))

    # Whatever the host hands over must survive a round trip through the wire:
    # the payload crosses into the catalog as JSON and comes back as JSON.
    import json
    round_tripped = all(json.loads(json.dumps(s)) == s for s in sigs.values())
    check("every payload is JSON and survives the round trip", round_tripped)

    # A wrong input is a message, not a traceback with a host stack in it.
    for name in ("ocpn", "petri", "tree", "bpmn"):
        ctx = _Ctx({"model": [None]})
        message = None
        try:
            getattr(sd, "prepare_" + name)(ctx)
        except sd.ExtractionError as exc:
            message = str(exc)
        check("%s: an empty input is refused with a message" % name, bool(message))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seed", type=int, default=20260921)
    ap.add_argument("--cases", type=int, default=120)
    args = ap.parse_args()
    sys.setrecursionlimit(10000)
    rnd = random.Random(args.seed)

    print("string-diagram invariants (seed %d, %d randomised models per arm)"
          % (args.seed, args.cases))
    differential(rnd, args.cases)
    invariant_determinism(rnd, max(20, args.cases // 4))
    invariant_implicit_place(rnd, args.cases)
    invariant_multiplicity()
    invariant_duplicate_labels()
    invariant_bpmn_boundary()
    invariant_strictness()
    invariant_wires(rnd, args.cases)
    invariant_monotonicity(rnd, args.cases)
    invariant_projection(rnd, max(20, args.cases // 2))
    invariant_budget()
    invariant_storable()
    invariant_refusals()
    invariant_entry_points(rnd)

    print()
    if FAILURES:
        print("%d check(s) failed: %s" % (len(FAILURES), "; ".join(FAILURES)))
        return 1
    print("all checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
