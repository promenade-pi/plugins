# Feature Extraction

> Teinemaa, I., Dumas, M., La Rosa, M. & Maggi, F.M. (2019). *Outcome-oriented
> predictive process monitoring: review and benchmark.* ACM TKDD 13(2).
> Object features follow Berti, A., Herforth, J., Qafari, M.S. & van der Aalst,
> W.M.P. (2023). *Graph-based feature extraction on object-centric event logs.*
> IJDSA.

Process mining ends where machine learning begins, and the join between them is
a table: one row per thing, one column per fact about it. This plugin produces
that table.

| Action | One row per | For |
|---|---|---|
| **Extract case features** | case | describing or modelling finished cases |
| **Extract prefix features** | case's first *k* events | predicting while a case is still running |
| **Extract object features** | object of a chosen type | the same, for an OCEL |

## It is a table, not a blob

The result is a real `FeatureTable` artifact: Parquet in storage, a view in
DuckDB. You can query it from the SQL panel, read it in the Python notebook as
a DataFrame, join it to anything else, and export it — because it is stored the
same way a log is.

That took a new door in the host. Until now a package could contribute an
inline blob (opaque to SQL and to every table view) or a log (a schema the host
defines). Neither is a *dataset*. `ActionContext.persistTable` is the third
shape: the plugin declares its relations in its manifest, hands over columns,
and the host checks them and writes the storage — the same rule `persistLog`
follows, and for the same reason.

The relation is declared **open**, which is what makes one column per activity
possible: `act:W_Completeren aanvraag` is not a name any manifest could have
known in advance. Declared columns stay required and checked; open ones are
typed from their values.

## Two rules

**Nothing is invented.** A feature is absent rather than zero when the log does
not record it. A case with no timestamps has no duration, and a zero would
claim it took none.

**A target never leaks.** If a column would give a model the answer, it is not
in the table:

- Choosing the case-duration target removes `duration_secs`, `ended_at` and
  both gap columns — every time feature that already contains it.
- Predicting *what happens next* is only offered by the prefix action, where
  the features are built from the first *k* events and the target is read from
  the events after them. A "next activity" column alongside case-level activity
  counts would be a model that scores beautifully and knows nothing.

The train/test split is by a hash of the subject id and a seed, never by
position. So it is reproducible, and two feature tables of the same log — cases
and prefixes — agree about which cases are test cases.

## What is checked, and what is not

`./package.sh` gates on `check.mjs`:

- the manifest is validated by **the host's own validator**, because the table
  declaration becomes physical storage and a bad column name must fail at
  build time rather than after a download;
- `check.py` covers the split (reproducible, the requested share, following the
  subject rather than its position, responsive to the seed) and the conversions
  every column passes through (no `NaN`, no infinity, nothing JSON cannot
  carry), plus the size guard.

What it does not cover is the feature building itself, which is pandas, and
pandas is not installed anywhere the gate can rely on. That half is verified
live against real logs — BPI 2012 and an OCEL — rather than claimed here.

## Limits

- The result crosses into the host as JSON, so a table is capped at about 20
  million cells. The error names which limit to lower.
- Activity and attribute columns are capped at the most frequent (50 and 40 by
  default). A log with 300 activities otherwise produces 300 mostly-empty
  columns: a slower table and a worse model, for no information.
- Attributes keep their recorded value rather than being one-hot encoded. A
  label is more useful in a table than an indicator column, and encoding it is
  one line wherever the model is trained.
