# Changelog

## 0.1.1

Authorship corrected to the **Promenade Team**. This plugin implements a
technique from the process-mining literature that ProM and pm4py also provide,
so the package is the team's work rather than one person's. The paper it
implements is credited in `citation`, unchanged.

## 0.1.0

First release. Three ways to turn a log into a table a model can learn from.

- **Extract case features** — one row per case: control flow, time, resources,
  case attributes, one column per activity, an optional case-duration target
  and a reproducible train/test split.
- **Extract prefix features** — one row per case's first *k* events, with
  count and index encodings and the three standard targets (next activity,
  remaining time, time to the next event). The features precede the target, so
  a model trained on it can be used on a case that is still running.
- **Extract object features** — one row per object of a chosen type, including
  how many objects of each other type it shares an event with: the
  object-centric feature that does not survive flattening.

Needed one addition to the host, generic:

- `ActionContext.persistTable` and `PluginManifest.artifactTypes[].table` — a
  package can now contribute a **dataset**, not only a blob or a log. The
  plugin declares its relations and columns; the host checks what it is handed
  and writes the storage. A relation may be declared `open` for columns no
  manifest could name in advance — one per activity in the log — which are
  typed from their values.
