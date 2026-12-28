#!/usr/bin/env python3
"""Offline checks for the parts of `plugin.py` that do not need pandas.

Run by `package.sh` (through `check.mjs`) before anything is packaged.

**What this covers, and what it does not.** The feature building itself is
pandas, and pandas is not installed anywhere this script can rely on — so the
groupby/pivot half is verified live, in the app, against real logs. What is
verified here is the half that is easy to get wrong and impossible to see
afterwards: the train/test split, and the conversions every column passes
through on its way out. A split that is not reproducible produces a table that
looks perfect and silently invalidates every score measured with it; a `NaN`
that survives to the boundary takes the whole result down with a JSON error
naming nothing.

`pandas` is stubbed rather than imported. Nothing here calls into it — the
module only needs the name to exist to finish importing.
"""

import importlib.util
import json
import math
import sys
import types
from pathlib import Path

HERE = Path(__file__).parent

for name in ("pandas", "numpy"):
    sys.modules.setdefault(name, types.ModuleType(name))

spec = importlib.util.spec_from_file_location("feature_plugin", HERE / "plugin.py")
plugin = importlib.util.module_from_spec(spec)
spec.loader.exec_module(plugin)

failures = []


def check(what, condition, detail=""):
    if condition:
        return
    failures.append(what)
    print(f"✗ {what}" + (f"\n    {detail}" if detail else ""), file=sys.stderr)


def equal(what, actual, expected):
    check(what, actual == expected, f"got      {actual!r}\n    wanted   {expected!r}")


# --- the split ---------------------------------------------------------

subjects = [f"case-{i}" for i in range(10_000)]

first = plugin._split_column(subjects, 0.7, 1)
again = plugin._split_column(subjects, 0.7, 1)
equal("the same subjects and seed give the same split", first, again)

share = first.count("train") / len(first)
check(
    "the training share is the share that was asked for",
    abs(share - 0.7) < 0.02,
    f"asked for 0.70, got {share:.3f}",
)

other_seed = plugin._split_column(subjects, 0.7, 2)
check(
    "a different seed gives a different split",
    sum(a != b for a, b in zip(first, other_seed)) > len(first) * 0.2,
    "the seed changed nothing, so it is decoration",
)

# The assignment must follow the *subject*, not its position: two feature
# tables of one log — cases and prefixes — otherwise disagree about which
# cases are test cases, and a model tuned on one can be evaluated on rows the
# other trained on.
shuffled = list(reversed(subjects))
reversed_split = plugin._split_column(shuffled, 0.7, 1)
by_subject = dict(zip(subjects, first))
equal(
    "a subject keeps its side of the split wherever it appears",
    reversed_split,
    [by_subject[s] for s in shuffled],
)

equal("no split column when none was asked for", plugin._split_column(subjects, 0, 1), None)
equal("a full training share leaves nothing to test on", set(plugin._split_column(subjects, 0.95, 3)), {"train", "test"})


# --- crossing the boundary --------------------------------------------

nan = float("nan")
equal("integers keep their value and lose NaN", plugin._ints([1, 2.0, None, nan]), [1, 2, None, None])
equal(
    "floats lose every value JSON cannot carry",
    plugin._floats([1.5, nan, float("inf"), float("-inf"), None, 2]),
    [1.5, None, None, None, None, 2.0],
)
equal("text keeps the value and loses NaN", plugin._texts(["a", 1, None, nan]), ["a", "1", None, None])

payload = {
    "ints": plugin._ints([1, nan]),
    "floats": plugin._floats([nan, 0.5]),
    "texts": plugin._texts([nan, "x"]),
}
try:
    json.dumps(payload)
    check("every conversion produces something JSON can carry", True)
except (TypeError, ValueError) as e:
    check("every conversion produces something JSON can carry", False, str(e))

check(
    "no converted number is a NaN or an infinity",
    all(
        v is None or (isinstance(v, (int, float)) and math.isfinite(v))
        for v in plugin._floats([nan, float("inf"), 1.0]) + plugin._ints([nan, 3])
    ),
)


# --- the size guard ----------------------------------------------------

wide = {f"c{i}": [0] * 5_000 for i in range(5_000)}
try:
    plugin._result("too big", wide, {}, {})
    check("a table too large to hand over is refused", False, "it was accepted")
except ValueError as e:
    check(
        "a table too large to hand over is refused, naming what to lower",
        "activity columns" in str(e),
        str(e),
    )

small = {"row_id": [0, 1], "subject": ["a", "b"]}
result = plugin._result("fine", small, {"row_id": "row number"}, {"subjects": 2})
equal("a table within the limit comes back in the shape the host expects", set(result), {"name", "table", "stats"})
equal("the relation is the one the manifest declares", list(result["table"]), ["features"])
equal("rows and columns are counted for the caller", (result["stats"]["rows"], result["stats"]["columns"]), (2, 2))


# --- ordering ----------------------------------------------------------

equal(
    "ties among equally frequent values are broken by name, so a re-run agrees",
    plugin._top({"b": 5, "a": 5, "c": 9}, 3),
    ["c", "a", "b"],
)
equal("asking for none keeps none", plugin._top({"a": 1}, 0), [])
check("a very long name is shortened rather than left to break a column", len(plugin._truncate("x" * 500)) <= 120)


print(f"{'FAILED' if failures else 'ok'}: {len(failures)} failure(s)")
sys.exit(1 if failures else 0)
