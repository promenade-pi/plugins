# What each feature is

Every column below is named in the panel with a one-line description; this is
the longer version, and the reasoning where there is any.

## Shared by all three actions

| Column | Meaning |
|---|---|
| `row_id` | Position of the row, 0-based. A stable handle when the subject id is not unique. |
| `subject` | What the row is about: a case id, or an object id. |
| `split` | `train` or `test`, when a training share was asked for. |

## Case features

One row per case in the log.

| Column | Meaning |
|---|---|
| `trace_idx` | The log's own case number — the id a filter uses. |
| `events` | How many events the case has. |
| `distinct_activities` | How many different activities. |
| `rework_events` | `events − distinct_activities`: events repeating something the case already did. Often the single most predictive number in a log about whether a case went wrong. |
| `first_activity`, `last_activity` | How the case opened and closed. |
| `duration_secs` | First to last event. |
| `started_at`, `ended_at` | Real timestamps. |
| `start_hour`, `start_weekday` | When the case opened — a Monday-morning case behaves differently from a Friday-evening one, and no other column carries that. |
| `mean_gap_secs`, `max_gap_secs` | The waiting inside the case, on average and at its worst. |
| `distinct_resources`, `first_resource` | Optional; needs a resource column. |
| `act:<activity>` | How many times the case did that activity. |
| `attr:<key>` | The case attribute, at its recorded value. |
| `target_duration_secs` | Optional target. Choosing it **removes** `duration_secs`, `ended_at`, `mean_gap_secs` and `max_gap_secs`. |

## Prefix features

One row per case, built from only its first *k* events — the table predictive
process monitoring is trained on. A case with *k* events or fewer is left out:
a prefix that covers the whole case has nothing after it to predict, and the
count of those is reported.

Everything above that is computable from a prefix, plus:

| Column | Meaning |
|---|---|
| `prefix_length` | *k*, so several prefix tables can be stacked. |
| `pos:1` … `pos:k` | The activity at each position — the *index encoding*, which keeps the order the counts throw away. Counts and positions together are the standard pairing in the benchmark this follows. |
| `elapsed_secs` | Time inside the prefix. Never beyond it. |
| `target_next_activity` | The activity immediately after the prefix. |
| `target_remaining_secs` | From the end of the prefix to the end of the case. |
| `target_next_gap_secs` | From the end of the prefix to the next event. |

The three targets are the three `extract_target_vector` variants elsewhere in
the field, computed the same way — and all three are prefix-based for the same
reason: they are questions about a case that has not finished.

## Object features

One row per object of a chosen type.

| Column | Meaning |
|---|---|
| `object_type` | The type the rows are about. |
| `events` | How many events touched the object. |
| `distinct_activities` | How many different activities touched it. |
| `duration_secs`, `started_at`, `ended_at` | The object's lifecycle, from the first event that touched it to the last. |
| `act:<activity>` | How many events of that activity touched it. |
| `rel:<type>` | How many distinct objects of another type share an event with it. |
| `attr:<key>` | The object attribute, at its earliest recorded value. |

`rel:<type>` is the column that justifies the action existing at all.
Flattening an OCEL to a case log picks one object type and every relationship
to the others disappears; here "this order is related to 4 items and 2
deliveries" is a number a model can use.

## Encoding choices

**Counts, not indicators, for activities.** `act:Pay = 2` distinguishes a case
that paid twice from one that paid once; a one-hot column cannot.

**Values, not one-hot, for attributes.** A table is read by people as well as
by models, and `attr:responsible = "Sara"` says something
`attr:responsible@Sara = 1` does not. One-hot encoding is one line wherever the
model is trained; recovering the label from indicator columns is not. An
attribute whose values are all numeric becomes a number, so that the arithmetic
a model does with it means something.

**Caps, not completeness.** Activities and attributes are kept most-frequent
first. Past a few dozen, columns are mostly empty everywhere and cost more —
in table size, in training time, in overfitting — than they carry.
