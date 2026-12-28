"""String diagrams for process mining: the cospan-algebra signature of a model,
and the equivalence certificate that compares two of them.

Implements the construction of Lee, Tino and Styles, "String Diagrams for
Process Mining" (arXiv:2609.20478). A model in any of four notations --
object-centric Petri net, accepting Petri net, process tree, BPMN -- is read as
one AND/OR graph (Definition 9), walked to its reach families and contexts
(Definition 10), and reduced to a *signature*: the finite set of generator
cospans (Definitions 11-12), one per activity per context, recording which
activity hands which typed object to which other activity and nothing about the
routing device -- place, gateway, operator node or binding set -- that carried
it. Equal signatures certify equal structure and hence equal trace language
(Theorem 6); included signatures certify included language (Corollary 3.1).

Why this is written from the paper rather than wrapping the authors' own
`proc-posets` package: that package is MIT and would have been welcome, but it
is not published to PyPI, so nothing here could install it, and vendoring a
base64 blob of it into this file would be worse to read and worse to maintain
than the ~600 lines the construction actually needs. It IS used, unmodified, as
the differential oracle this plugin's `check/` suite runs against -- see
`check/reference/` and README.md.

Four places where this deliberately does not do what `proc-posets` does, each
checked by its own invariant in `check/run.py`:

  * BPMN start and end events are **boundary mediators**, per the instance-map
    table of the paper's Section 4.4 -- not absorbing activities, as
    `adapters/from_bpmn.py` makes them. Read as activities, a BPMN diagram and
    the process tree of the same behaviour can never share a signature, so
    every tree-to-BPMN comparison reports a difference that is pure notation.
    `boundaryEvents: "activity"` restores the other reading.
  * Arc **multiplicity** is carried. Definition 9 types every edge with a
    weight in N>=1 + {var} and Definition 12 turns that into the leg-count
    constraint system; the reference's Petri-net path drops it, so two OCPNs
    differing only in a variable arc come out equal. Promenade's OCPN payload
    records `variable` per arc, and here it reaches the generator.
  * Two transitions sharing an activity label stay **two nodes**. Remark 9
    reads them as one activity's several firing modes, which the labelling
    re-identifies downstream and which acquire "one generator per mode"; the
    reference's `from_petri` keys its activity nodes by label, so the modes
    collapse into a single node whose ports are then AND-combined -- turning a
    choice between modes into a synchronisation of all of them.
  * A signature too large to materialise is an **error**, not a silent
    downgrade. `resolution: "projection"` computes the typed-arity projection
    instead, and says in the payload that it is not the Theorem 6 certificate.

Everything else follows `proc-posets`' operational reading, so the differential
oracle is meaningful: a cycle cut contributes the empty bundle rather than no
bundle, a backward dead end is a zero-left origin rather than a bottom leg, and
an untyped step inherits the type nearest the endpoint.

Stdlib only -- no pm4py, no numpy, no networkx.
"""

import json
from collections import Counter, defaultdict

AND, XOR, OR = "AND", "XOR", "OR"

#: Forward boundary endpoint: an object that runs off the end of the model at a
#: bare sink. Definition 10's top. Never a real activity label.
TOP = "⊤"

#: Hard ceiling on the inclusive-choice explosion. An OR gateway over k
#: branches denotes 2^k - 1 AND-bindings (Definition 22); past this the model
#: is telling us it is not really an inclusive choice.
OR_BRANCH_LIMIT = 12

NOTATION_LABEL = {
    "ObjectCentricPetriNet": "object-centric Petri net",
    "AcceptingPetriNet": "Petri net",
    "ProcessTree": "process tree",
    "Bpmn": "BPMN",
}


class ExtractionError(Exception):
    """A model this construction cannot read, said precisely."""


# ---------------------------------------------------------------------------
# The AND/OR graph (Definition 9)
# ---------------------------------------------------------------------------


class Graph:
    """Nodes are activities A or mediators R; every edge carries an object type
    and a weight.

    `typ` is `None` for the untyped specialisation (Corollary 4.1), where the
    single trivial type is carried by every edge. `mult` is `1` or `"var"` --
    Promenade's payloads record no integer arc weight above one, so the third
    case of Definition 9's `wt` never arises and is not represented.
    """

    def __init__(self):
        self.activities = {}          # node id -> activity label
        self.mediators = {}           # node id -> AND | XOR | OR
        self.boundary_labels = set()  # labels that are notation boundary, not process
        self.out = defaultdict(list)  # node -> [(target, typ, mult)]
        self.inn = defaultdict(list)  # node -> [(source, typ, mult)]
        self.object_types = set()

    def add_activity(self, node, label, boundary=False):
        self.activities[node] = label
        if boundary:
            self.boundary_labels.add(label)
        return node

    def add_mediator(self, node, kind):
        self.mediators[node] = kind
        return node

    def add_edge(self, src, tgt, typ=None, mult=1):
        self.out[src].append((tgt, typ, mult))
        self.inn[tgt].append((src, typ, mult))
        if typ is not None:
            self.object_types.add(typ)

    def validate(self):
        """The two structural rules an AND/OR graph obeys here.

        An activity-to-activity edge has no mediator to read a context off, and
        a mediator that touched two object types would be converting one into
        another -- a privilege Remark 13 reserves for activities, and the
        condition (Definition 17) that makes a typed wire's type single-valued
        in the first place. Both are repaired by the instance maps rather than
        left to the caller, so a failure here is a bug in this file.
        """
        for src, edges in self.out.items():
            if src not in self.activities:
                continue
            for tgt, _, _ in edges:
                if tgt in self.activities:
                    raise ExtractionError(
                        "internal: edge %s -> %s joins two activities" % (src, tgt))
        for node in self.mediators:
            types = {t for _, t, _ in self.out[node] if t is not None}
            types |= {t for _, t, _ in self.inn[node] if t is not None}
            if len(types) > 1:
                raise ExtractionError(
                    "the routing node %r carries more than one object type (%s); only an "
                    "activity may consume one type and produce another"
                    % (node, ", ".join(sorted(types))))


# ---------------------------------------------------------------------------
# The four instance maps (Sections 4.1-4.4)
# ---------------------------------------------------------------------------


def graph_from_ocpn(payload):
    """Object-centric Petri net (Section 4.1).

    Places are XOR mediators -- a token in one is left by one producer and
    taken by one consumer, a choice. Observable transitions are activities,
    their pre-set join and post-set split being the AND that Definition 10's
    families already apply over an activity's own ports. A silent transition is
    a transparent AND mediator and yields no generator.
    """
    g = Graph()
    places = payload.get("places") or []
    transitions = payload.get("transitions") or []
    arcs = payload.get("arcs") or []
    if not transitions:
        raise ExtractionError("this object-centric Petri net has no transitions")

    place_type = {}
    for p in places:
        pid = str(p.get("id"))
        place_type[pid] = p.get("objectType")
        g.add_mediator("place:" + pid, XOR)

    node_of = {}
    for t in transitions:
        tid = str(t.get("id"))
        activity = t.get("activity")
        if activity is None:
            node_of[tid] = g.add_mediator("tau:" + tid, AND)
        else:
            node_of[tid] = g.add_activity("act:" + tid, str(activity))

    def endpoint(ref):
        ref = ref or {}
        rid = str(ref.get("id"))
        if ref.get("kind") == "place":
            if "place:" + rid not in g.mediators:
                raise ExtractionError("an arc names place %r, which the net does not have" % rid)
            return "place:" + rid
        if rid not in node_of:
            raise ExtractionError("an arc names transition %r, which the net does not have" % rid)
        return node_of[rid]

    for a in arcs:
        typ = a.get("objectType")
        mult = "var" if a.get("variable") else 1
        g.add_edge(endpoint(a.get("source")), endpoint(a.get("target")), typ, mult)

    g.validate()
    return g


def graph_from_petri(payload):
    """Accepting Petri net -- Section 4.1 in the untyped specialisation
    (Corollary 4.1): the same map with the single trivial object type, which is
    represented here as no type at all.
    """
    g = Graph()
    labels = payload.get("labels") or []
    places = payload.get("places") or []
    if not labels:
        raise ExtractionError("this Petri net has no transitions")

    for i, _ in enumerate(places):
        g.add_mediator("place:%d" % i, XOR)
    node_of = {}
    for i, label in enumerate(labels):
        if label is None:
            node_of[i] = g.add_mediator("tau:%d" % i, AND)
        else:
            node_of[i] = g.add_activity("act:%d" % i, str(label))

    for pair in payload.get("place_to_transition") or []:
        p, t = int(pair[0]), int(pair[1])
        g.add_edge("place:%d" % p, node_of[t])
    for pair in payload.get("transition_to_place") or []:
        t, p = int(pair[0]), int(pair[1])
        g.add_edge(node_of[t], "place:%d" % p)

    g.validate()
    return g


def graph_from_tree(payload):
    """Process tree (Section 4.3).

    Compiled node by node into a flow fragment with one entry and one exit,
    stitched as the operator prescribes. Operator nodes carry no generator of
    their own -- an operator is a mediator, exactly as a gateway is.

    A silent leaf is a transparent AND mediator. Two adjacent leaves cannot be
    wired directly (no mediator to read a context off), so a sequence always
    inserts a pass-through between consecutive children.
    """
    nodes = payload.get("nodes") or []
    root = payload.get("root")
    if not nodes or not isinstance(root, int) or root >= len(nodes):
        raise ExtractionError("this process tree has no root node")

    g = Graph()
    counter = [0]

    def fresh(kind, tag):
        counter[0] += 1
        return g.add_mediator("%s:%d" % (tag, counter[0]), kind)

    def compile_node(i, seen):
        if i in seen:
            raise ExtractionError("this process tree contains a cycle at node %d" % i)
        node = nodes[i]
        op = node.get("operator")
        children = node.get("children") or []
        if op is None:
            if node.get("label") is None:
                m = fresh(AND, "tau")
                return m, m
            act = g.add_activity("act:%d" % i, str(node["label"]))
            return act, act
        frags = [compile_node(c, seen | {i}) for c in children]
        if not frags:
            raise ExtractionError("operator node %d has no children" % i)
        if op == "sequence":
            entry, prev = frags[0]
            for nxt_entry, nxt_exit in frags[1:]:
                mid = fresh(AND, "seq")
                g.add_edge(prev, mid)
                g.add_edge(mid, nxt_entry)
                prev = nxt_exit
            return entry, prev
        if op in ("xor", "parallel", "or"):
            kind = {"xor": XOR, "parallel": AND, "or": OR}[op]
            if kind is OR and len(frags) > OR_BRANCH_LIMIT:
                raise ExtractionError(
                    "an inclusive choice over %d branches denotes 2^%d - 1 bindings "
                    "(Definition 22); this construction stops at %d"
                    % (len(frags), len(frags), OR_BRANCH_LIMIT))
            split = fresh(kind, "split")
            join = fresh(kind, "join")
            for c_entry, c_exit in frags:
                g.add_edge(split, c_entry)
                g.add_edge(c_exit, join)
            return split, join
        if op == "loop":
            do_entry, do_exit = frags[0]
            if len(frags) == 1:
                return do_entry, do_exit
            split = fresh(XOR, "loopsplit")
            back = fresh(XOR, "loopback")
            g.add_edge(do_exit, split)
            for r_entry, r_exit in frags[1:]:
                g.add_edge(split, r_entry)
                g.add_edge(r_exit, back)
            g.add_edge(back, do_entry)
            return do_entry, split
        raise ExtractionError(
            "the %r operator is outside the four notations this construction covers "
            "(sequence, exclusive choice, parallel, inclusive choice and loop); "
            "Section 6.3 of the paper leaves partially ordered operators open" % op)

    compile_node(root, frozenset())
    g.validate()
    return g


_BPMN_GATEWAY = {
    "exclusiveGateway": XOR,
    "parallelGateway": AND,
    "inclusiveGateway": OR,
}


def graph_from_bpmn(payload, events="mediator"):
    """BPMN (Section 4.4).

    Tasks are activities, gateways are mediators -- exclusive XOR, parallel
    AND, inclusive the XOR over non-empty AND-bindings of Definition 22.

    Start and end events are where the paper and `proc-posets` part company.
    The instance-map table of Section 4.4 lists them under AND mediators, "the
    start and end events, where a walk ends at bottom or top"; the reference
    adapter makes them absorbing activities. `events="mediator"` is the paper,
    and the default, because a start event is where the process begins rather
    than something the process does, and reading it as an activity means a BPMN
    diagram never shares a signature with the process tree it was converted
    from. `events="activity"` is the reference reading, kept because the choice
    is a real modelling position and not this plugin's to settle silently; the
    resulting generators are flagged as boundary and left out of the verdict.
    """
    g = Graph()
    nodes = payload.get("nodes") or []
    flows = payload.get("flows") or []
    if not nodes:
        raise ExtractionError("this BPMN diagram has no flow objects")

    node_of, is_mediator = {}, {}
    for n in nodes:
        nid = str(n.get("id"))
        kind = n.get("kind")
        if kind in _BPMN_GATEWAY:
            node_of[nid] = g.add_mediator("gw:" + nid, _BPMN_GATEWAY[kind])
            is_mediator[nid] = True
        elif kind in ("startEvent", "endEvent"):
            if events == "activity":
                node_of[nid] = g.add_activity(
                    "ev:" + nid, "␀%s %s␀" % (kind, nid), boundary=True)
                is_mediator[nid] = False
            else:
                node_of[nid] = g.add_mediator("ev:" + nid, AND)
                is_mediator[nid] = True
        else:
            node_of[nid] = g.add_activity("act:" + nid, str(n.get("label") or nid))
            is_mediator[nid] = False

    for i, f in enumerate(flows):
        src, tgt = str(f.get("source")), str(f.get("target"))
        if src not in node_of or tgt not in node_of:
            raise ExtractionError("a sequence flow names a node the diagram does not have")
        if not is_mediator[src] and not is_mediator[tgt]:
            # Inserting a type-preserving pass-through on an activity-to-activity
            # flow leaves every reached family unchanged (Section 4.4), and is
            # what keeps the graph an AND/OR graph.
            mid = g.add_mediator("flow:%d" % i, AND)
            g.add_edge(node_of[src], mid)
            g.add_edge(mid, node_of[tgt])
        else:
            g.add_edge(node_of[src], node_of[tgt])

    for node, kind in g.mediators.items():
        if kind is OR and len(g.out[node]) > OR_BRANCH_LIMIT:
            raise ExtractionError(
                "an inclusive gateway over %d branches denotes 2^%d - 1 bindings "
                "(Definition 22); this construction stops at %d"
                % (len(g.out[node]), len(g.out[node]), OR_BRANCH_LIMIT))

    g.validate()
    return g


# ---------------------------------------------------------------------------
# The walk (Definition 10)
# ---------------------------------------------------------------------------


def _and(children):
    """AND: one bundle per choice of one bundle from each branch, unioned."""
    if not children:
        return {frozenset()}
    out = {frozenset()}
    for child in children:
        nxt = set()
        for acc in out:
            for b in child:
                nxt.add(acc | b)
        out = nxt
        if not out:
            return set()
    return out


def _or(children):
    """Inclusive choice: the XOR over the non-empty subsets' AND-bindings."""
    out = set()
    n = len(children)
    for mask in range(1, 1 << n):
        picked = [children[j] for j in range(n) if mask & (1 << j)]
        out |= _and(picked)
    return out


def _xor(children):
    out = set()
    for c in children:
        out |= c
    return out if out else {frozenset()}


def _combine(kind, children):
    if kind == XOR:
        return _xor(children)
    if kind == OR:
        return _or(children)
    return _and(children)


def _traverse(g, node, typ, mult, visited, forward):
    """The reached family from `node`, as a set of bundles of typed endpoints.

    An endpoint is `(label, typ, mult)`. `typ` is the type nearest the endpoint
    on the path walked so far -- an untyped step inherits it, which is how a
    silent mediator carries typing across. `mult` is fixed by the edge at the
    activity's own end of the path and is only passed along.
    """
    if node in g.activities:
        return {frozenset({(g.activities[node], typ, mult)})}
    if node in visited:
        # The walk visits each node at most once per path, so a cyclic model is
        # finite here. The cut contributes nothing rather than blocking the
        # branch it is on.
        return {frozenset()}
    visited = visited | {node}
    nbrs = g.out[node] if forward else g.inn[node]
    if not nbrs:
        if forward:
            # A bare sink: the object leaves the model. Kept as an endpoint so
            # that an activity with a mix of continuing and terminating
            # branches does not silently absorb the terminating one.
            return {frozenset({(TOP, typ, mult)})}
        # A bare source is a zero-left origin, not a boundary leg: minting one
        # would force a single origin per run and rule out a legal multi-type
        # co-start.
        return {frozenset()}
    children = []
    for nxt, e_typ, _ in nbrs:
        children.append(_traverse(
            g, nxt, e_typ if e_typ is not None else typ, mult, visited, forward))
    return _combine(g.mediators[node], children)


def _strip_termini(bundles):
    return {frozenset(e for e in b if e[0] != TOP) for b in bundles}


def _collapse_pure_terminus(bundles):
    """A bundle that is entirely boundary means the activity is a pure
    terminus, whose canonical interface is empty on that side. A mixed bundle
    keeps its boundary leg -- that object really does end here."""
    out = set()
    for b in bundles:
        if b and all(e[0] == TOP for e in b):
            out.add(frozenset())
        else:
            out.add(b)
    return out


def forward_family(g, a, termini):
    F = _and([_traverse(g, tgt, typ, mult, frozenset(), True)
              for tgt, typ, mult in g.out[a]])
    return _collapse_pure_terminus(F) if termini == "explicit" else _strip_termini(F)


def backward_family(g, a):
    return _and([_traverse(g, src, typ, mult, frozenset(), False)
                 for src, typ, mult in g.inn[a]])


# ---------------------------------------------------------------------------
# Generators (Definitions 11-12) and the signature
# ---------------------------------------------------------------------------


def extract_signature(g, termini="absorbed", budget=20000, progress=None):
    """Every activity, every context, one generator each.

    Returns `(generators, warnings)`, a generator being
    `(label, left_legs, right_legs)` with a leg `(src, typ, tgt, mult)`.
    Multiplicity is part of the leg, so two generators alike but for a variable
    arc are two generators -- Definition 12 compares constraint systems by
    their solutions, and `n >= 0` and `n = 1` do not have the same ones.
    """
    gens, warnings = set(), []
    activities = sorted(g.activities, key=lambda n: (g.activities[n], n))
    total = 0
    for i, node in enumerate(activities):
        label = g.activities[node]
        B = backward_family(g, node)
        F = forward_family(g, node, termini)
        total += len(B) * len(F)
        if total > budget:
            raise ExtractionError(
                "this model has more than %d generator contexts (reached at %r). That is "
                "the construction working, not failing -- an activity shared across k "
                "object types has a context for every combination of its neighbours, and "
                "the count is exponential in k. Raise the budget to materialise them, or "
                "switch the resolution to the typed-arity projection, which stays small "
                "but is not the Theorem 6 certificate." % (budget, label))
        for P in B:
            for S in F:
                left = frozenset((src, typ, label, mult) for (src, typ, mult) in P)
                right = frozenset((label, typ, tgt, mult) for (tgt, typ, mult) in S)
                gens.add((label, left, right))
        if progress and len(activities) > 20 and i % 10 == 0:
            progress(0.2 + 0.5 * i / len(activities), "extracting %s" % label)

    mixed = _mixed_type_wires(g)
    if mixed:
        warnings.append(
            "%d typed wire%s ran through a path carrying more than one object type; the "
            "type nearest the endpoint was used. A silent transition that converts one "
            "object type into another is the usual cause (Remark 7)."
            % (len(mixed), "" if len(mixed) == 1 else "s"))
    return gens, warnings


def _mixed_type_wires(g):
    """Nodes from which a walk can leave carrying a different type than it
    arrived with -- the type-consistency failure Remark 7 says to report rather
    than hide behind an invented boundary."""
    bad = set()
    for node, kind in g.mediators.items():
        seen = {t for _, t, _ in g.inn[node] if t is not None}
        seen |= {t for _, t, _ in g.out[node] if t is not None}
        if len(seen) > 1:
            bad.add(node)
    return bad


def extract_projection(g, termini="absorbed"):
    """The typed-arity projection: per activity, the achievable multisets of
    typed legs on each side, without recording which neighbour is on them.

    This is what stays computable when the full context set does not. Each
    side's profiles are folded one arc at a time and deduplicated after every
    fold in the reduced space, so the working set is bounded by the number of
    distinct profiles -- the output -- rather than by the product over arcs.

    It is a projection of the signature and not a substitute for it: two models
    can agree here and differ in which activities the wires actually join.
    """
    rows = set()
    for node in sorted(g.activities, key=lambda n: (g.activities[n], n)):
        label = g.activities[node]
        for left in _side_profiles(g, node, False, termini):
            for right in _side_profiles(g, node, True, termini):
                rows.add((label, left, right))
    return rows


def _side_profiles(g, node, forward, termini):
    edges = g.out[node] if forward else g.inn[node]
    collapse = forward and termini == "explicit"
    # state: (counter over (typ, mult), has a non-boundary leg)
    states = {(frozenset(), False)}
    for nxt, typ, mult in edges:
        contribs = set()
        for bundle in _traverse(g, nxt, typ, mult, frozenset(), forward):
            counts, real = Counter(), False
            for lab, t, m in bundle:
                if lab == TOP and not collapse:
                    continue
                counts[(t, m)] += 1
                if lab != TOP:
                    real = True
            contribs.add((frozenset(counts.items()), real))
        if not contribs:
            return set()
        nxt_states = set()
        for acc, acc_real in states:
            base = Counter(dict(acc))
            for delta, delta_real in contribs:
                merged = Counter(base)
                for key, n in delta:
                    merged[key] += n
                nxt_states.add((frozenset(merged.items()), acc_real or delta_real))
        states = nxt_states
    if collapse:
        return {frozenset() if (profile and not real) else profile
                for profile, real in states}
    return {profile for profile, _ in states}


# ---------------------------------------------------------------------------
# Payload assembly
# ---------------------------------------------------------------------------


def _leg_key(leg):
    """A total order over legs that survives an object type of `None`, and does
    not go through a set's iteration order -- which is seeded per process, so a
    payload sorted through one would differ between two runs of the same
    input."""
    src, typ, tgt, mult = leg
    return (src, "" if typ is None else str(typ), tgt, str(mult))


def _profile_key(profile):
    """The same, for a projection's frozenset of `((type, mult), count)`."""
    return tuple(sorted((("" if t is None else str(t)), str(m), n)
                        for (t, m), n in profile))


#: Payloads above this are refused. The host keeps an artifact's value inline
#: only up to 2 MB and stores nothing beyond that, so a larger signature would
#: read correctly for one session and come back empty after a reload -- an
#: artifact that quietly forgets what it is. The limit sits below the host's,
#: leaving room for the envelope around the value.
MAX_PAYLOAD_BYTES = 1_700_000


def _arity_of(counts, type_ix):
    """The notation-independent shape of one boundary side: how many legs of
    each object type and multiplicity. Two notations name their neighbours
    differently but agree on this."""
    out = []
    for (t, m), n in sorted(counts.items(),
                            key=lambda kv: (("" if kv[0][0] is None else str(kv[0][0])),
                                            str(kv[0][1]))):
        row = {"t": type_ix[t], "n": n}
        if m == "var":
            row["v"] = 1
        out.append(row)
    return out


def arity_of_legs(legs):
    """`[(type, variable, count)]` for a decoded side, sorted. The shape a
    comparison keys on, and the one a projection stores directly."""
    counts = Counter((typ, var) for (_other, typ, var) in legs)
    return [(t, v, n) for (t, v), n in
            sorted(counts.items(), key=lambda kv: (("" if kv[0][0] is None else str(kv[0][0])),
                                                   kv[0][1]))]


def decode_arity(sig, arity):
    """`[(type, variable, count)]` for a projection row's stored arity."""
    types = sig.get("types") or [None]
    return [(types[a.get("t", 0)] if a.get("t", 0) < len(types) else None,
             bool(a.get("v")), a.get("n", 1))
            for a in arity or []]


def signature_payload(g, notation, resolution, termini, warnings):
    """The wire format.

    Activity labels and object types are interned into two tables and every
    leg names them by index. Written out in full, one generator is three
    repetitions of two long activity names, and a twenty-activity net with
    eight thousand generators came to 3.4 MB of mostly the same strings --
    past what the host stores, so the artifact emptied on reload. Interned it
    is under a tenth of that.

    A leg also drops the endpoint it shares with its own generator: the target
    of a left leg is always the activity, and the source of a right leg is.
    And an arity is a count of the legs by type, so it is derived where the
    legs are present rather than stored beside them.
    """
    labels = sorted({lab for lab in g.activities.values()})
    activities = [lab for lab in labels if lab not in g.boundary_labels]
    label_ix = {lab: i for i, lab in enumerate(labels)}

    object_types = sorted(t for t in g.object_types)
    # `None` is the untyped specialisation's single trivial type, and it sits
    # in the table like any other entry so that a leg's type is always an
    # index and never a special case.
    type_table = [None] + object_types
    type_ix = {t: i for i, t in enumerate(type_table)}

    generators, wires = [], {}

    def note_wire(src, typ, tgt, mult):
        if src == TOP or tgt == TOP:
            return
        key = (src, typ, tgt)
        wires[key] = wires.get(key, False) or (mult == "var")

    def leg(other, typ, mult):
        out = {"a": label_ix[other] if other in label_ix else -1, "t": type_ix[typ]}
        if mult == "var":
            # Definition 12: a variable arc constrains its leg to n >= 0
            # rather than pinning it to one object.
            out["v"] = 1
        return out

    if resolution == "projection":
        rows = extract_projection(g, termini)
        for label, left, right in sorted(
                rows, key=lambda r: (r[0], _profile_key(r[1]), _profile_key(r[2]))):
            generators.append({
                "label": label_ix[label],
                "boundary": 1 if label in g.boundary_labels else 0,
                "leftArity": _arity_of(dict(left), type_ix),
                "rightArity": _arity_of(dict(right), type_ix),
            })
        # A projection has no concrete neighbours, so the typed-wire chart is
        # read off the graph's own activity-to-activity reachability instead.
        for src, typ, tgt, mult in _direct_wires(g):
            note_wire(src, typ, tgt, mult)
    else:
        gens, extra = extract_signature(g, termini)
        warnings = list(warnings) + list(extra)
        for label, left, right in sorted(
                gens,
                key=lambda x: (x[0],
                               tuple(sorted(map(_leg_key, x[1]))),
                               tuple(sorted(map(_leg_key, x[2]))))):
            left_legs = sorted(left, key=_leg_key)
            right_legs = sorted(right, key=_leg_key)
            generators.append({
                "label": label_ix[label],
                "boundary": 1 if label in g.boundary_labels else 0,
                "left": [leg(src, typ, mult) for (src, typ, _t, mult) in left_legs],
                "right": [leg(tgt, typ, mult) for (_s, typ, tgt, mult) in right_legs],
            })
            for (src, typ, tgt, mult) in left_legs + right_legs:
                note_wire(src, typ, tgt, mult)

    wire_rows = []
    for (s, t, g2), v in sorted(
            wires.items(),
            key=lambda kv: (kv[0][0], "" if kv[0][1] is None else str(kv[0][1]), kv[0][2])):
        row = {"s": label_ix[s], "d": label_ix[g2], "t": type_ix[t]}
        if v:
            row["v"] = 1
        wire_rows.append(row)

    payload = {
        "format": 1,
        "notation": notation,
        "notationLabel": NOTATION_LABEL.get(notation, notation),
        "resolution": resolution,
        "termini": termini,
        "labels": labels,
        "types": type_table,
        "objectTypes": object_types,
        "typed": bool(object_types),
        "activities": activities,
        # Labels that are the notation opening or closing the system rather
        # than the process doing something. Theorem 6(ii) keeps them out of the
        # verdict; the comparison needs to know which they are.
        "boundaryLabels": sorted(g.boundary_labels),
        "generators": generators,
        "wires": wire_rows,
        "warnings": warnings,
        "certificate": resolution == "full",
        "stats": {
            "generators": len(generators),
            "activities": len(activities),
            "objectTypes": len(object_types),
            "wires": len(wire_rows),
            "boundaryGenerators": sum(1 for x in generators if x["boundary"]),
        },
    }

    size = len(json.dumps(payload, separators=(",", ":")))
    payload["stats"]["bytes"] = size
    if size > MAX_PAYLOAD_BYTES:
        raise ExtractionError(
            "this signature is %.1f MB, and an artifact stops being stored past about "
            "%.1f MB — it would read correctly now and come back empty after a "
            "reload. It has %d generators, which is the construction working rather "
            "than failing: an activity shared across k object types has a context for "
            "every combination of its neighbours. Switch the resolution to the "
            "typed-arity projection, which stays small but is not the Theorem 6 "
            "certificate."
            % (size / 1e6, MAX_PAYLOAD_BYTES / 1e6, len(generators)))
    return payload


def decode(sig):
    """A signature's generators with their labels and types spelled out.

    Yields `(label, left, right, boundary)` with each side a list of
    `(other_label, type, variable)`. The comparison and the checks work here
    rather than on the interned form, because two signatures intern against
    their own tables and an index means nothing across them."""
    labels = sig.get("labels") or []
    types = sig.get("types") or [None]

    def side(legs):
        out = []
        for p in legs or []:
            a = p.get("a", -1)
            out.append((labels[a] if 0 <= a < len(labels) else "?",
                        types[p.get("t", 0)] if p.get("t", 0) < len(types) else None,
                        bool(p.get("v"))))
        return out

    for gen in sig.get("generators") or []:
        i = gen.get("label", -1)
        yield (labels[i] if 0 <= i < len(labels) else "?",
               side(gen.get("left")), side(gen.get("right")), bool(gen.get("boundary")))


def decode_wires(sig):
    """`(src, type, tgt, variable)` for each typed wire."""
    labels = sig.get("labels") or []
    types = sig.get("types") or [None]
    for w in sig.get("wires") or []:
        yield (labels[w["s"]], types[w.get("t", 0)], labels[w["d"]], bool(w.get("v")))


def _direct_wires(g):
    """Activity-to-activity typed links, read straight off the graph. Used for
    the wire chart of a projection, where no concrete generator carries them."""
    out = set()
    for node, label in g.activities.items():
        for tgt, typ, mult in g.out[node]:
            for bundle in _traverse(g, tgt, typ, mult, frozenset(), True):
                for (lab, t, m) in bundle:
                    if lab != TOP:
                        out.add((label, t, lab, m))
    return out


# ---------------------------------------------------------------------------
# The certificate (Lemma 6.1, Theorem 6)
# ---------------------------------------------------------------------------


def _rows_of(sig):
    """Every non-boundary generator of `sig`, decoded, with boundary legs
    dropped.

    Dropping the leg is the operational reading of Theorem 6(ii)'s "the start
    and end generators take no part". A BPMN diagram states where it begins
    with a start event and a process tree does not; keeping that leg would
    make every such pair differ over a fact about notation. Whether the model
    *had* a boundary is still visible -- those generators are listed
    separately in the report -- it just does not decide the verdict.
    """
    boundary = set(sig.get("boundaryLabels") or [])
    out = []
    for label, left, right, is_boundary in decode(sig):
        if is_boundary:
            continue
        out.append((label,
                    [p for p in left if p[0] not in boundary],
                    [p for p in right if p[0] not in boundary]))
    return out


def _generator_key(label, left, right):
    def side(legs):
        return tuple(sorted((other, "" if typ is None else str(typ), bool(var))
                            for (other, typ, var) in legs))
    return (label, side(left), side(right))


def _arity_key(label, left_arity, right_arity):
    # An arity counts legs by type and cannot tell which of them reached a
    # boundary, so a projection of a model with boundary activities is
    # compared as it stands. The report says so.
    def side(arity):
        return tuple(sorted(("" if t is None else str(t), bool(v), n)
                            for (t, v, n) in arity))
    return (label, side(left_arity), side(right_arity))


def compare_signatures(left, right, left_name="baseline", right_name="candidate"):
    """Two signatures, one verdict.

    Boundary generators are excluded from the verdict, exactly as Theorem 6(ii)
    prescribes: the start and end generators state an assumption of the
    analysis (Section 3.5) and their encoding is the notation's own convention,
    so two models written in notations that open and close differently are
    compared without either being rewritten.
    """
    certificate = bool(left.get("certificate")) and bool(right.get("certificate"))

    def index(sig):
        """key -> the entries sharing it, each `(label, left arity, right
        arity, left legs, right legs)`. Legs are `None` where the signature is
        a projection and does not have them."""
        out = defaultdict(list)
        if certificate:
            for label, lefts, rights in _rows_of(sig):
                out[_generator_key(label, lefts, rights)].append(
                    (label, arity_of_legs(lefts), arity_of_legs(rights), lefts, rights))
            return out
        # At least one side is a projection, so both are compared at arity
        # level. A full signature's arity is counted off its legs; a
        # projection stores it directly, having no legs to count.
        if sig.get("certificate"):
            for label, lefts, rights in _rows_of(sig):
                la, ra = arity_of_legs(lefts), arity_of_legs(rights)
                out[_arity_key(label, la, ra)].append((label, la, ra, lefts, rights))
            return out
        labels = sig.get("labels") or []
        for gen in sig.get("generators") or []:
            if gen.get("boundary"):
                continue
            i = gen.get("label", -1)
            label = labels[i] if 0 <= i < len(labels) else "?"
            la = decode_arity(sig, gen.get("leftArity"))
            ra = decode_arity(sig, gen.get("rightArity"))
            out[_arity_key(label, la, ra)].append((label, la, ra, None, None))
        return out

    li, ri = index(left), index(right)
    shared = set(li) & set(ri)
    only_left = set(li) - set(ri)
    only_right = set(ri) - set(li)

    if not only_left and not only_right:
        verdict = "equal"
    elif not only_left:
        verdict = "left-included"
    elif not only_right:
        verdict = "right-included"
    else:
        verdict = "incomparable"

    # The row table is a listing, not the verdict: the counts above it are
    # exact and complete whatever is listed below. Two nets with eight
    # thousand generators produced a four-megabyte report, past what an
    # artifact stores, and a table nobody was ever going to read to the end.
    # Differing rows come first and nearly in full, because that is where a
    # disagreement lives; matching rows are a sample.
    all_keys = sorted(set(li) | set(ri), key=lambda k: (k[0], str(k[1]), str(k[2])))
    differing = [k for k in all_keys if k not in shared]
    matching = [k for k in all_keys if k in shared]
    listed = differing[:MAX_DIFFERING_ROWS] + matching[:MAX_MATCHING_ROWS]
    omitted = {"differing": max(0, len(differing) - MAX_DIFFERING_ROWS),
               "matching": max(0, len(matching) - MAX_MATCHING_ROWS)}

    rows = []
    for k in sorted(listed, key=lambda k: (k[0], str(k[1]), str(k[2]))):
        sample = (li.get(k) or ri.get(k))[0]
        rows.append({
            "label": sample[0],
            "arity": _arity_text(sample[1], sample[2]),
            "left": _row_side(li.get(k)),
            "right": _row_side(ri.get(k)),
            "status": ("match" if k in shared else ("left-only" if k in li else "right-only")),
        })

    boundary_rows = []
    for sig, which in ((left, "left"), (right, "right")):
        for label, lefts, rights, is_boundary in decode(sig):
            if not is_boundary:
                continue
            boundary_rows.append({
                "side": which, "label": label,
                "arity": _arity_text(arity_of_legs(lefts), arity_of_legs(rights))})

    notes = _notes(left, right, certificate, verdict, left_name, right_name)
    return {
        "verdict": verdict,
        "certificate": certificate,
        "basis": "generator cospans" if certificate else "typed arity projection",
        "names": {"left": left_name, "right": right_name},
        "notations": {
            "left": left.get("notationLabel") or left.get("notation"),
            "right": right.get("notationLabel") or right.get("notation"),
        },
        "reading": _reading(verdict, certificate, left_name, right_name),
        "rows": rows,
        "rowsOmitted": omitted,
        "boundaryRows": boundary_rows[:MAX_BOUNDARY_ROWS],
        "wireMatrix": _wire_matrix(left, right),
        "notes": notes,
        "activities": sorted(set(left.get("activities") or [])
                             | set(right.get("activities") or [])),
        "stats": {
            "shared": len(shared),
            "onlyLeft": len(only_left),
            "onlyRight": len(only_right),
            "leftGenerators": sum(len(v) for v in li.values()),
            "rightGenerators": sum(len(v) for v in ri.values()),
            "boundaryExcluded": len(boundary_rows),
        },
    }


#: How much of the row table a report carries. The verdict and the counts are
#: always exact; these bound the listing beneath them so a report of two large
#: models stays an artifact the host can store.
MAX_DIFFERING_ROWS = 1500
MAX_MATCHING_ROWS = 150
MAX_BOUNDARY_ROWS = 100
MAX_ROW_WIRES = 8


def _row_side(entries):
    """What one side of a comparison row shows: how many generators share this
    key, and the wires they run on."""
    if not entries:
        return None
    wires = set()
    for label, _la, _ra, lefts, rights in entries:
        for (other, _t, _v) in lefts or []:
            wires.add("%s \u2192 %s" % (other, label))
        for (other, _t, _v) in rights or []:
            wires.add("%s \u2192 %s" % (label, other))
    listed = sorted(wires)
    return {"count": len(entries), "wires": listed[:MAX_ROW_WIRES],
            "moreWires": max(0, len(listed) - MAX_ROW_WIRES)}


def _arity_text(left_arity, right_arity):
    def side(arity):
        if not arity:
            return "\u00b7"
        parts = []
        for (t, var, n) in arity:
            name = t if t is not None else "\u2217"
            if n != 1:
                name += "\u00d7%d" % n
            if var:
                name += "*"
            parts.append(name)
        return " ".join(parts)
    return "%s \u2192 %s" % (side(left_arity), side(right_arity))


def _reading(verdict, certificate, left_name, right_name):
    if not certificate:
        base = {
            "equal": "The two models agree on every activity's typed arity.",
            "left-included": "Every typed arity of %s occurs in %s." % (left_name, right_name),
            "right-included": "Every typed arity of %s occurs in %s." % (right_name, left_name),
            "incomparable": "Each model has typed arities the other does not.",
        }[verdict]
        return base + (" This is the projection, not the certificate: it records how many "
                       "typed objects each activity takes and returns, not which activities "
                       "they come from. Re-run both extractions at full resolution for a "
                       "verdict that certifies anything.")
    return {
        "equal": ("The two models have the same signature, so they are structurally "
                  "equivalent and admit the same traces (Theorem 6). They describe the same "
                  "process, whatever their notations and however differently they route it. "
                  "Read “the same traces” as the paper defines it -- the orderings "
                  "the signature's own diagrams allow. A signature says nothing about an "
                  "initial marking (Remark 5), so this is not a claim that two nets fire the "
                  "same sequences from a particular one."),
        "left-included": ("%s's signature is contained in %s's, so every trace of %s is a "
                          "trace of %s under any monotone selection (Corollary 3.1). The "
                          "rows below marked as present only in %s are where it allows more."
                          % (left_name, right_name, left_name, right_name, right_name)),
        "right-included": ("%s's signature is contained in %s's, so every trace of %s is a "
                           "trace of %s under any monotone selection (Corollary 3.1). The "
                           "rows below marked as present only in %s are where it allows more."
                           % (right_name, left_name, right_name, left_name, left_name)),
        "incomparable": ("Each model has generators the other does not, so neither "
                         "signature contains the other. The models are structurally "
                         "different; whether they nonetheless admit the same traces is a "
                         "separate question this certificate does not answer, since "
                         "structural equivalence is strictly finer than trace equivalence "
                         "(Lemma 6.3)."),
    }[verdict]


def _notes(left, right, certificate, verdict, left_name, right_name):
    notes = []
    lt, rt = bool(left.get("typed")), bool(right.get("typed"))
    if lt != rt:
        notes.append(
            "%s is typed over %d object type%s and %s is untyped. A typed wire and an "
            "untyped one are different wires, so no generator can match across that "
            "boundary and the verdict below is about notations, not about the processes. "
            "Compare two typed models, or flatten both."
            % (left_name if lt else right_name,
               len((left if lt else right).get("objectTypes") or []),
               "" if len((left if lt else right).get("objectTypes") or []) == 1 else "s",
               right_name if lt else left_name))
    elif lt and rt:
        lo, ro = set(left.get("objectTypes") or []), set(right.get("objectTypes") or [])
        if lo != ro:
            notes.append(
                "The two models are typed over different object types (%s versus %s). "
                "Generators over a type only one model has can never match."
                % (", ".join(sorted(lo)) or "none", ", ".join(sorted(ro)) or "none"))
    if left.get("termini") != right.get("termini"):
        notes.append(
            "One signature surfaces its termini as explicit boundary legs and the other "
            "absorbs them, which changes the right-hand side of every final activity. "
            "Re-extract both the same way before reading the verdict.")
    if not certificate:
        notes.append(
            "At least one side is a typed-arity projection, so the comparison runs at that "
            "coarser level. Equality here does not certify equal structure.")
        if (left.get("boundaryLabels") or []) != (right.get("boundaryLabels") or []):
            notes.append(
                "One model states its start and end as flow objects and the other does "
                "not. At full resolution those legs are dropped from the verdict; an "
                "arity only counts legs and cannot tell which reached a boundary, so the "
                "activities at either end of the process will differ here for that reason "
                "alone.")
    for side, sig in ((left_name, left), (right_name, right)):
        for w in sig.get("warnings") or []:
            notes.append("%s: %s" % (side, w))
    return notes


def _wire_matrix(left, right):
    """Figure 20's chart: one cell per ordered activity pair, holding the typed
    wires that join them and which signature each one came from."""
    def wire_set(sig):
        # Boundary wires are excluded for the same reason boundary generators
        # are: present on one side only whenever the two notations open the
        # system differently, and never about the process.
        boundary = set(sig.get("boundaryLabels") or [])
        return {(src, typ, tgt, var) for (src, typ, tgt, var) in decode_wires(sig)
                if src not in boundary and tgt not in boundary}

    lw, rw = wire_set(left), wire_set(right)
    activities = sorted({w[0] for w in lw | rw} | {w[2] for w in lw | rw})
    cells = defaultdict(list)
    for w in sorted(lw | rw, key=lambda w: (w[0], w[2], "" if w[1] is None else str(w[1]), w[3])):
        src, typ, tgt, var = w
        where = "both" if (w in lw and w in rw) else ("left" if w in lw else "right")
        cells[(src, tgt)].append({"type": typ, "variable": var, "where": where})
    return {
        "activities": activities,
        "objectTypes": sorted({str(w[1]) for w in lw | rw}),
        "cells": [{"from": k[0], "to": k[1], "wires": v} for k, v in
                  sorted(cells.items(), key=lambda kv: (kv[0][0], kv[0][1]))],
        "counts": {"both": len(lw & rw), "onlyLeft": len(lw - rw), "onlyRight": len(rw - lw)},
    }


# ---------------------------------------------------------------------------
# Action entry points
# ---------------------------------------------------------------------------


def _single_input(ctx, role, what):
    payload = (ctx.inputs.get(role) or [None])[0]
    if not isinstance(payload, dict):
        raise ExtractionError("this action needs an inline %s payload" % what)
    return payload


def _extract_params(params):
    resolution = params.get("resolution") or "full"
    if resolution not in ("full", "projection"):
        resolution = "full"
    termini = params.get("termini") or "absorbed"
    if termini not in ("absorbed", "explicit"):
        termini = "absorbed"
    return resolution, termini


def _run_extraction(builder, notation, prepared, params, ctx):
    resolution, termini = _extract_params(params)
    ctx.progress(0.15, "reading the model as an AND/OR graph")
    g = builder(prepared)
    ctx.progress(0.35, "walking reach families")
    payload = signature_payload(g, notation, resolution, termini, [])
    ctx.progress(0.95, "writing the signature")
    payload["name"] = "Signature of %s" % NOTATION_LABEL.get(notation, notation)
    return payload


def prepare_ocpn(ctx):
    return _single_input(ctx, "model", "ObjectCentricPetriNet")


def finalize_ocpn(prepared, params, ctx):
    return _run_extraction(graph_from_ocpn, "ObjectCentricPetriNet", prepared, params, ctx)


def prepare_petri(ctx):
    return _single_input(ctx, "model", "AcceptingPetriNet")


def finalize_petri(prepared, params, ctx):
    return _run_extraction(graph_from_petri, "AcceptingPetriNet", prepared, params, ctx)


def prepare_tree(ctx):
    return _single_input(ctx, "model", "ProcessTree")


def finalize_tree(prepared, params, ctx):
    return _run_extraction(graph_from_tree, "ProcessTree", prepared, params, ctx)


def prepare_bpmn(ctx):
    return _single_input(ctx, "model", "Bpmn")


def finalize_bpmn(prepared, params, ctx):
    events = params.get("boundaryEvents") or "mediator"
    if events not in ("mediator", "activity"):
        events = "mediator"
    return _run_extraction(lambda p: graph_from_bpmn(p, events), "Bpmn", prepared, params, ctx)


def prepare_compare(ctx):
    left = _single_input(ctx, "baseline", "CospanSignature")
    right = _single_input(ctx, "candidate", "CospanSignature")
    for role, sig in (("baseline", left), ("candidate", right)):
        if not isinstance(sig.get("generators"), list):
            raise ExtractionError("the %s input is not a cospan signature" % role)
    return {"left": left, "right": right}


def finalize_compare(prepared, params, ctx):
    ctx.progress(0.3, "comparing generator inventories")
    left, right = prepared["left"], prepared["right"]
    # A signature carries its notation, not the name of the artifact it was
    # read from -- the host owns names and can rename an artifact after the
    # fact. Two signatures of the same notation are told apart by their slot.
    left_name = left.get("notationLabel") or "baseline"
    right_name = right.get("notationLabel") or "candidate"
    if left_name == right_name:
        left_name, right_name = left_name + " (baseline)", right_name + " (candidate)"
    report = compare_signatures(left, right, left_name, right_name)
    ctx.progress(0.9, "writing the certificate")
    report["name"] = "Signature comparison"
    return report
