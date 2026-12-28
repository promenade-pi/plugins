"""Feature Extraction — a log becomes a table a model can learn from.

Three actions, one shape of result. Each produces a `FeatureTable`: one row
per *subject* — a case, a prefix of a case, or an object — and one column per
thing known about it.

    cases      one row per case            what a finished case looked like
    prefixes   one row per case's first k  what was known while it ran
    objects    one row per object          the object-centric counterpart

Why this is a table and not a blob: everything anyone does with features —
join them, filter them, export them, read them into a DataFrame, train on
them — is a thing you do to a table. The host gained `persistTable` for
exactly this, and the columns below are checked against the schema this
package declares before any of them reach storage.

Two rules run through all three:

  * **Nothing is invented.** A feature is absent rather than zero when the log
    does not record it. A case with no timestamps has no duration; a column of
    zeros would claim it took no time.
  * **A target never leaks.** If a column would tell a model the answer, it is
    not in the table. That is why the case action offers only a duration
    target (and then drops every time feature), and why predicting what
    happens next lives in the prefix action, where the features genuinely
    precede the answer.
"""

import math
import zlib

import pandas as pd

# The result crosses into the host as JSON text, so a table's size is a real
# limit rather than a matter of taste. Roughly 20 million cells is where the
# encode/parse pair stops being worth waiting for; the message says which knob
# to turn rather than leaving a wedged tab.
MAX_CELLS = 20_000_000


# --- crossing the boundary ---------------------------------------------
#
# The result is handed over as JSON (`json.dumps` in the pyodide worker), so
# numpy's own scalar types never survive: `int64` is not JSON-serialisable and
# `NaN` is not JSON. Every column therefore leaves through one of these, which
# is also the single place "missing" becomes `None` rather than a float nobody
# asked for.


def _ints(values):
    return [None if v is None or (isinstance(v, float) and math.isnan(v)) else int(v) for v in values]


def _floats(values):
    out = []
    for v in values:
        if v is None:
            out.append(None)
            continue
        f = float(v)
        out.append(None if math.isnan(f) or math.isinf(f) else f)
    return out


def _texts(values):
    out = []
    for v in values:
        if v is None or (isinstance(v, float) and math.isnan(v)):
            out.append(None)
        else:
            out.append(str(v))
    return out


def _micros(series):
    """A timestamp column as epoch microseconds, the host's own convention."""
    stamps = pd.to_datetime(series, errors="coerce", utc=True)
    out = []
    for v in stamps:
        if pd.isna(v):
            out.append(None)
        else:
            out.append(int(v.value // 1000))
    return out


def _split_column(subjects, fraction, seed):
    """Train/test by a hash of the subject id, not by position.

    Deterministic on purpose, and deterministic *per subject* rather than per
    row: two feature tables of the same log — case features and prefix
    features, say — then agree about which cases are test cases, and a model
    tuned on one cannot be evaluated on rows the other trained on.
    """
    if not fraction:
        return None
    cut = int(fraction * 1_000_000)
    return [
        "train" if (zlib.crc32(f"{seed}:{s}".encode("utf-8")) % 1_000_000) < cut else "test"
        for s in subjects
    ]


def _truncate(name, limit=120):
    return name if len(name) <= limit else f"{name[: limit - 1]}…"


def _top(counts, limit):
    """The `limit` most common keys, ties broken by name so a re-run agrees."""
    ordered = sorted(counts.items(), key=lambda kv: (-kv[1], str(kv[0])))
    return [str(key) for key, _ in ordered[: max(0, limit)]]


def _dictionary(entries):
    """What each column means, for the panel and for whoever reads it later."""
    return {name: kind for name, kind in entries}


# --- shared SQL --------------------------------------------------------


async def _case_events(ctx):
    events = await ctx.sql(
        """
        SELECT trace_idx, activity, ts, resource, event_idx
        FROM {event}
        ORDER BY trace_idx, ts NULLS LAST, event_idx
        LIMIT {maxEvents}
        """
    )
    total = int((await ctx.sql("SELECT COUNT(*) AS n FROM {event}"))["n"].iloc[0])
    cases = await ctx.sql("SELECT trace_idx, case_id FROM {trace}")
    return events, cases, total


async def _case_attributes(ctx, enabled, limit):
    if not enabled or limit <= 0:
        return None
    try:
        return await ctx.sql("SELECT trace_idx, key, type, value FROM {trace_attr}")
    except Exception:
        # A log with no case-attribute relation at all: not an error, just a
        # log that carries nothing to add.
        return None


def _attribute_columns(frame, keys_on, limit, subjects_index):
    """Case/object attributes as columns, at their recorded value.

    Not one-hot encoded. A table is read by people as well as by models, and
    `attr:responsible = "Sara"` says something `attr:responsible@Sara = 1`
    does not; encoding it is one line wherever the model is trained, and
    un-encoding it is not. Numeric-looking attributes become numbers so that
    the arithmetic a model does with them means something.
    """
    if frame is None or len(frame) == 0:
        return {}, []
    counts = frame.groupby("key")[keys_on].nunique().to_dict()
    kept = _top(counts, limit)
    columns = {}
    described = []
    for key in kept:
        rows = frame[frame["key"] == key]
        # One value per subject: the first recorded, which for a case
        # attribute is the only one there is.
        picked = rows.drop_duplicates(subset=[keys_on], keep="first").set_index(keys_on)["value"]
        aligned = picked.reindex(subjects_index)
        numeric = pd.to_numeric(aligned, errors="coerce")
        name = f"attr:{_truncate(str(key))}"
        if numeric.notna().sum() >= aligned.notna().sum() and aligned.notna().sum() > 0:
            columns[name] = _floats(numeric)
            described.append((name, "attribute (number)"))
        else:
            columns[name] = _texts(aligned)
            described.append((name, "attribute (text)"))
    return columns, described


def _activity_columns(pairs, subjects_index, limit, prefix="act:"):
    """One column per activity: how many times the subject did it.

    Capped at the most frequent, because a log with 300 activities otherwise
    produces 300 columns of which most are zero everywhere — a slower table
    and a worse model, for no information.
    """
    if limit <= 0 or len(pairs) == 0:
        return {}, [], 0
    counts = pairs.groupby("activity").size().to_dict()
    kept = _top(counts, limit)
    wide = (
        pairs[pairs["activity"].isin(kept)]
        .groupby(["subject", "activity"])
        .size()
        .unstack(fill_value=0)
        .reindex(index=subjects_index, columns=kept, fill_value=0)
    )
    columns = {}
    described = []
    for activity in kept:
        name = f"{prefix}{_truncate(str(activity))}"
        columns[name] = _ints(wide[activity].fillna(0))
        described.append((name, "activity count"))
    return columns, described, len(counts) - len(kept)


def _gaps(stamps):
    """Mean and longest gap between consecutive events, in seconds.

    Through `Timedelta.total_seconds()` rather than by subtracting integers:
    a datetime column carries its own unit, and DuckDB's is microseconds, not
    the nanoseconds `astype("int64")` is usually assumed to give. Getting that
    wrong is silent — every duration comes out a thousand times too small and
    still looks like a plausible number.
    """
    diffs = stamps.diff().dropna()
    if len(diffs) == 0:
        return None, None
    seconds = diffs.dt.total_seconds()
    return float(seconds.mean()), float(seconds.max())


def _result(name, columns, dictionary, stats):
    """The payload shape `persistTable` expects."""
    rows = len(next(iter(columns.values()))) if columns else 0
    if rows * len(columns) > MAX_CELLS:
        raise ValueError(
            f"this would be a table of {rows} rows and {len(columns)} columns, which is more than "
            f"this runtime can hand over in one piece. Lower “Most activity columns” or "
            f"“Most attribute columns”, or filter the log first."
        )
    return {
        "name": name,
        "table": {"features": columns},
        "stats": {
            **stats,
            "rows": rows,
            "columns": len(columns),
            "dictionary": dictionary,
        },
    }


# --- case features -----------------------------------------------------


async def prepare_cases(ctx):
    ctx.progress(0.1, "reading events")
    events, cases, total = await _case_events(ctx)
    ctx.progress(0.6, "reading case attributes")
    attributes = await _case_attributes(ctx, True, 10_000)
    return {"events": events, "cases": cases, "total": total, "attributes": attributes}


def finalize_cases(prepared, params, ctx):
    events = prepared["events"].copy()
    cases = prepared["cases"]
    fetched = len(events)

    if fetched == 0:
        raise ValueError("this log has no events, so there is nothing to build features from")

    ctx.progress(0.1, "grouping by case")
    events["ts"] = pd.to_datetime(events["ts"], errors="coerce", utc=True)
    events["activity"] = events["activity"].astype(str)
    grouped = events.groupby("trace_idx", sort=True)

    index = pd.Index(sorted(events["trace_idx"].unique()), name="trace_idx")
    case_ids = cases.drop_duplicates(subset=["trace_idx"]).set_index("trace_idx")["case_id"].reindex(index)
    subjects = [str(c) if c is not None and not pd.isna(c) else str(i) for i, c in zip(index, case_ids)]

    columns = {
        "row_id": list(range(len(index))),
        "subject": subjects,
        "trace_idx": _ints(index),
    }
    described = [
        ("row_id", "row number"),
        ("subject", "the case id"),
        ("trace_idx", "the log's own case number"),
    ]

    columns["events"] = _ints(grouped.size().reindex(index))
    columns["distinct_activities"] = _ints(grouped["activity"].nunique().reindex(index))
    # Rework: events doing something the case has already done. The one
    # control-flow feature that is a number rather than a count per activity,
    # and the one most often predictive of a case going wrong.
    repeated = grouped.size() - grouped["activity"].nunique()
    columns["rework_events"] = _ints(repeated.reindex(index))
    columns["first_activity"] = _texts(grouped["activity"].first().reindex(index))
    columns["last_activity"] = _texts(grouped["activity"].last().reindex(index))
    described += [
        ("events", "how many events"),
        ("distinct_activities", "how many different activities"),
        ("rework_events", "events repeating an activity the case already did"),
        ("first_activity", "the first activity"),
        ("last_activity", "the last activity"),
    ]

    target = str(params.get("target") or "none")
    timed = events.dropna(subset=["ts"])
    by_case = timed.groupby("trace_idx")

    duration = (by_case["ts"].max() - by_case["ts"].min()).dt.total_seconds().reindex(index)

    if params.get("timeFeatures", True):
        starts = by_case["ts"].min().reindex(index)
        # With a duration target every one of these is the answer written
        # another way, so the choice is between a leaking table and a smaller
        # one. `docs/features.md` says so too; silently shipping the first is
        # what makes a model look brilliant and be useless.
        if target != "case_duration":
            columns["duration_secs"] = _floats(duration)
            columns["ended_at"] = _micros(by_case["ts"].max().reindex(index))
            gap_mean, gap_max = [], []
            for case in index:
                if case in by_case.groups:
                    mean, longest = _gaps(by_case.get_group(case)["ts"])
                else:
                    mean, longest = None, None
                gap_mean.append(mean)
                gap_max.append(longest)
            columns["mean_gap_secs"] = _floats(gap_mean)
            columns["max_gap_secs"] = _floats(gap_max)
            described += [
                ("duration_secs", "first to last event, in seconds"),
                ("ended_at", "the last event's timestamp"),
                ("mean_gap_secs", "mean time between consecutive events"),
                ("max_gap_secs", "the longest wait inside the case"),
            ]
        columns["started_at"] = _micros(starts)
        columns["start_hour"] = _ints([None if pd.isna(s) else s.hour for s in starts])
        columns["start_weekday"] = _ints([None if pd.isna(s) else s.weekday() for s in starts])
        described += [
            ("started_at", "the first event's timestamp"),
            ("start_hour", "hour of day the case started, 0–23"),
            ("start_weekday", "day of week the case started, Monday = 0"),
        ]

    if params.get("resourceFeatures", False) and "resource" in events.columns:
        resources = events.dropna(subset=["resource"])
        if len(resources) > 0:
            by_resource = resources.groupby("trace_idx")
            columns["distinct_resources"] = _ints(by_resource["resource"].nunique().reindex(index).fillna(0))
            columns["first_resource"] = _texts(by_resource["resource"].first().reindex(index))
            described += [
                ("distinct_resources", "how many different people worked on it"),
                ("first_resource", "who did the first event"),
            ]

    dropped_activities = 0
    if params.get("activityCounts", True):
        ctx.progress(0.5, "counting activities")
        pairs = events.rename(columns={"trace_idx": "subject"})[["subject", "activity"]]
        activity_columns, activity_described, dropped_activities = _activity_columns(
            pairs, index, int(params.get("maxActivityColumns", 50) or 0)
        )
        columns.update(activity_columns)
        described += activity_described

    if params.get("caseAttributes", True):
        ctx.progress(0.7, "reading case attributes")
        attribute_columns, attribute_described = _attribute_columns(
            prepared["attributes"], "trace_idx", int(params.get("maxAttributeColumns", 40) or 0), index
        )
        columns.update(attribute_columns)
        described += attribute_described

    if target == "case_duration":
        columns["target_duration_secs"] = _floats(duration)
        described.append(("target_duration_secs", "TARGET — first to last event, in seconds"))

    split = _split_column(subjects, float(params.get("trainFraction", 0) or 0), int(params.get("seed", 1) or 0))
    if split:
        columns["split"] = split
        described.append(("split", "train or test"))

    ctx.log(f"{len(index)} cases, {len(columns)} columns")
    return _result(
        "Case features",
        columns,
        _dictionary(described),
        {
            "subjects": len(index),
            "target": target,
            "droppedActivities": dropped_activities,
            "fetchedEvents": fetched,
            "totalEvents": prepared["total"],
            "truncated": fetched < prepared["total"],
        },
    )


# --- prefix features ---------------------------------------------------


async def prepare_prefixes(ctx):
    ctx.progress(0.1, "reading events")
    events, cases, total = await _case_events(ctx)
    ctx.progress(0.6, "reading case attributes")
    attributes = await _case_attributes(ctx, True, 10_000)
    return {"events": events, "cases": cases, "total": total, "attributes": attributes}


def finalize_prefixes(prepared, params, ctx):
    k = max(1, int(params.get("prefixLength", 3) or 1))
    target = str(params.get("target") or "next_activity")
    events = prepared["events"].copy()
    if len(events) == 0:
        raise ValueError("this log has no events, so there is nothing to build features from")

    events["ts"] = pd.to_datetime(events["ts"], errors="coerce", utc=True)
    events["activity"] = events["activity"].astype(str)
    events["position"] = events.groupby("trace_idx").cumcount()
    lengths = events.groupby("trace_idx").size()

    # A prefix that is the whole case is not a prediction: there is no next
    # event for it to be about. Those cases are left out and counted, rather
    # than kept with an empty target that would quietly train on nothing.
    eligible = lengths[lengths > k].index
    index = pd.Index(sorted(eligible), name="trace_idx")
    if len(index) == 0:
        longest = int(lengths.max()) if len(lengths) else 0
        raise ValueError(
            f"no case has more than {k} events (the longest has {longest}), so no prefix of {k} has "
            f"anything after it to predict. Lower the prefix length."
        )

    ctx.progress(0.3, f"building prefixes of {k}")
    inside = events[events["trace_idx"].isin(eligible) & (events["position"] < k)]
    after = events[events["trace_idx"].isin(eligible) & (events["position"] >= k)]

    cases = prepared["cases"].drop_duplicates(subset=["trace_idx"]).set_index("trace_idx")["case_id"]
    case_ids = cases.reindex(index)
    subjects = [str(c) if c is not None and not pd.isna(c) else str(i) for i, c in zip(index, case_ids)]

    grouped = inside.groupby("trace_idx")
    columns = {
        "row_id": list(range(len(index))),
        "subject": subjects,
        "trace_idx": _ints(index),
        "prefix_length": [k] * len(index),
        "distinct_activities": _ints(grouped["activity"].nunique().reindex(index)),
        "rework_events": _ints((grouped.size() - grouped["activity"].nunique()).reindex(index)),
    }
    described = [
        ("row_id", "row number"),
        ("subject", "the case id"),
        ("trace_idx", "the log's own case number"),
        ("prefix_length", "how many events this row saw"),
        ("distinct_activities", "how many different activities in the prefix"),
        ("rework_events", "repeats inside the prefix"),
    ]

    if params.get("positions", True):
        # The index encoding: what happened at each step, which the counts
        # throw away. Together the two are the standard pairing.
        for position in range(k):
            at = inside[inside["position"] == position].set_index("trace_idx")["activity"].reindex(index)
            name = f"pos:{position + 1}"
            columns[name] = _texts(at)
            described.append((name, f"the activity at position {position + 1}"))

    inside_ts = inside.dropna(subset=["ts"])
    if params.get("timeFeatures", True) and len(inside_ts) > 0:
        by_case = inside_ts.groupby("trace_idx")
        starts = by_case["ts"].min().reindex(index)
        columns["elapsed_secs"] = _floats(
            (by_case["ts"].max() - by_case["ts"].min()).dt.total_seconds().reindex(index)
        )
        columns["started_at"] = _micros(starts)
        columns["start_hour"] = _ints([None if pd.isna(s) else s.hour for s in starts])
        columns["start_weekday"] = _ints([None if pd.isna(s) else s.weekday() for s in starts])
        described += [
            ("elapsed_secs", "seconds from the case's first event to the end of the prefix"),
            ("started_at", "the case's first event"),
            ("start_hour", "hour of day the case started, 0–23"),
            ("start_weekday", "day of week the case started, Monday = 0"),
        ]

    if params.get("resourceFeatures", False) and "resource" in inside.columns:
        resources = inside.dropna(subset=["resource"])
        if len(resources) > 0:
            by_resource = resources.groupby("trace_idx")
            columns["distinct_resources"] = _ints(by_resource["resource"].nunique().reindex(index).fillna(0))
            described.append(("distinct_resources", "different people inside the prefix"))

    if params.get("activityCounts", True):
        pairs = inside.rename(columns={"trace_idx": "subject"})[["subject", "activity"]]
        activity_columns, activity_described, _ = _activity_columns(
            pairs, index, int(params.get("maxActivityColumns", 50) or 0)
        )
        columns.update(activity_columns)
        described += activity_described

    if params.get("caseAttributes", True):
        attribute_columns, attribute_described = _attribute_columns(
            prepared["attributes"], "trace_idx", int(params.get("maxAttributeColumns", 40) or 0), index
        )
        columns.update(attribute_columns)
        described += attribute_described

    ctx.progress(0.8, "taking the target from what came next")
    following = after.sort_values(["trace_idx", "position"]).groupby("trace_idx")
    if target == "next_activity":
        columns["target_next_activity"] = _texts(following["activity"].first().reindex(index))
        described.append(("target_next_activity", "TARGET — the activity after the prefix"))
    else:
        last_inside = inside_ts.groupby("trace_idx")["ts"].max().reindex(index) if len(inside_ts) else None
        after_ts = after.dropna(subset=["ts"])
        if target == "remaining_secs":
            end = after_ts.groupby("trace_idx")["ts"].max().reindex(index)
            value = None if last_inside is None else (end - last_inside).dt.total_seconds()
            columns["target_remaining_secs"] = _floats(value if value is not None else [None] * len(index))
            described.append(("target_remaining_secs", "TARGET — seconds from the prefix to the case's end"))
        else:
            nxt = after_ts.groupby("trace_idx")["ts"].min().reindex(index)
            value = None if last_inside is None else (nxt - last_inside).dt.total_seconds()
            columns["target_next_gap_secs"] = _floats(value if value is not None else [None] * len(index))
            described.append(("target_next_gap_secs", "TARGET — seconds until the next event"))

    split = _split_column(subjects, float(params.get("trainFraction", 0) or 0), int(params.get("seed", 1) or 0))
    if split:
        columns["split"] = split
        described.append(("split", "train or test"))

    ctx.log(f"{len(index)} prefixes of {k}, {len(columns)} columns")
    return _result(
        "Prefix features",
        columns,
        _dictionary(described),
        {
            "subjects": len(index),
            "prefixLength": k,
            "target": target,
            "casesTooShort": int(len(lengths) - len(index)),
            "fetchedEvents": len(events),
            "totalEvents": prepared["total"],
            "truncated": len(events) < prepared["total"],
        },
    )


# --- object features ---------------------------------------------------


async def prepare_objects(ctx):
    ctx.progress(0.1, "reading objects")
    objects = await ctx.sql("SELECT object_id, object_type FROM {object}")
    ctx.progress(0.3, "reading event-object relations")
    relations = await ctx.sql(
        """
        SELECT r.object_id, r.event_id, e.activity, e.ts
        FROM {e2o} r JOIN {event} e ON e.event_id = r.event_id
        """
    )
    ctx.progress(0.7, "reading object attributes")
    try:
        attributes = await ctx.sql(
            """
            SELECT object_id, name AS key, value, ts
            FROM {object_attr}
            ORDER BY object_id, ts NULLS FIRST
            """
        )
    except Exception:
        attributes = None
    return {"objects": objects, "relations": relations, "attributes": attributes}


def finalize_objects(prepared, params, ctx):
    objects = prepared["objects"].copy()
    relations = prepared["relations"].copy()
    objects["object_type"] = objects["object_type"].astype(str)
    chosen = params.get("objectType")
    if isinstance(chosen, list):
        chosen = chosen[0] if chosen else None
    if not chosen:
        counts = objects.groupby("object_type").size().to_dict()
        chosen = _top(counts, 1)[0] if counts else None
    if not chosen:
        raise ValueError("this log declares no object types, so there is nothing to describe")

    mine = objects[objects["object_type"] == str(chosen)]
    index = pd.Index(sorted(mine["object_id"].astype(str).unique()), name="object_id")
    if len(index) == 0:
        raise ValueError(f"this log has no objects of type “{chosen}”")

    relations["object_id"] = relations["object_id"].astype(str)
    relations["activity"] = relations["activity"].astype(str)
    relations["ts"] = pd.to_datetime(relations["ts"], errors="coerce", utc=True)
    ours = relations[relations["object_id"].isin(set(index))]

    ctx.progress(0.3, f"summarising {len(index)} objects of type {chosen}")
    grouped = ours.groupby("object_id")
    columns = {
        "row_id": list(range(len(index))),
        "subject": [str(o) for o in index],
        "object_type": [str(chosen)] * len(index),
        "events": _ints(grouped.size().reindex(index).fillna(0)),
        "distinct_activities": _ints(grouped["activity"].nunique().reindex(index).fillna(0)),
    }
    described = [
        ("row_id", "row number"),
        ("subject", "the object id"),
        ("object_type", "the type these rows are about"),
        ("events", "how many events touched this object"),
        ("distinct_activities", "how many different activities"),
    ]

    if params.get("timeFeatures", True):
        timed = ours.dropna(subset=["ts"])
        if len(timed) > 0:
            by_time = timed.groupby("object_id")
            starts = by_time["ts"].min().reindex(index)
            ends = by_time["ts"].max().reindex(index)
            columns["duration_secs"] = _floats((ends - starts).dt.total_seconds())
            columns["started_at"] = _micros(starts)
            columns["ended_at"] = _micros(ends)
            described += [
                ("duration_secs", "first to last event that touched the object"),
                ("started_at", "the first event that touched it"),
                ("ended_at", "the last event that touched it"),
            ]

    dropped = 0
    if params.get("activityCounts", True):
        pairs = ours.rename(columns={"object_id": "subject"})[["subject", "activity"]]
        activity_columns, activity_described, dropped = _activity_columns(
            pairs, index, int(params.get("maxActivityColumns", 50) or 0)
        )
        columns.update(activity_columns)
        described += activity_described

    if params.get("relatedObjects", True):
        ctx.progress(0.6, "counting related objects")
        # Objects that share an event with this one, counted per type. This is
        # the feature a flattened log cannot express at all — flattening picks
        # one object type and the relationships to every other disappear.
        types = objects.set_index(objects["object_id"].astype(str))["object_type"]
        others = relations[relations["object_id"].isin(set(types.index))]
        joined = ours[["object_id", "event_id"]].merge(
            others[["object_id", "event_id"]].rename(columns={"object_id": "other_id"}),
            on="event_id",
        )
        joined = joined[joined["object_id"] != joined["other_id"]]
        joined["other_type"] = joined["other_id"].map(types)
        if len(joined) > 0:
            counted = joined.groupby(["object_id", "other_type"])["other_id"].nunique().unstack(fill_value=0)
            for other_type in sorted(str(c) for c in counted.columns):
                name = f"rel:{_truncate(other_type)}"
                columns[name] = _ints(counted[other_type].reindex(index).fillna(0))
                described.append((name, f"distinct {other_type} objects sharing an event"))

    if params.get("objectAttributes", True) and prepared["attributes"] is not None:
        attributes = prepared["attributes"].copy()
        attributes["object_id"] = attributes["object_id"].astype(str)
        attribute_columns, attribute_described = _attribute_columns(
            attributes[attributes["object_id"].isin(set(index))],
            "object_id",
            int(params.get("maxAttributeColumns", 40) or 0),
            index,
        )
        columns.update(attribute_columns)
        described += attribute_described

    split = _split_column(
        [str(o) for o in index], float(params.get("trainFraction", 0) or 0), int(params.get("seed", 1) or 0)
    )
    if split:
        columns["split"] = split
        described.append(("split", "train or test"))

    ctx.log(f"{len(index)} objects of type {chosen}, {len(columns)} columns")
    return _result(
        f"Object features · {chosen}",
        columns,
        _dictionary(described),
        {"subjects": len(index), "objectType": str(chosen), "droppedActivities": dropped},
    )
