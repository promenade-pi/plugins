# Changelog

## 0.1.1

Authorship corrected to the **Promenade Team**. This plugin implements a
technique from the process-mining literature that ProM and pm4py also provide,
so the package is the team's work rather than one person's. The paper it
implements is credited in `citation`, unchanged.

## 0.1.0

First release. Trace clustering over trace profiles, after Song, Günther &
van der Aalst (BPM Workshops 2008).

- **One action**, `Cluster the cases`: profiles from up to four perspectives,
  four distances, four linkages, and a cut scored by silhouette at every level.
- **Two views**: the cluster list, with what distinguishes each cluster and an
  **Extract as a log** button, and the merge tree with the cut drawn on it.
- The merge tree is cached between runs of `finalize`, so the number of
  clusters re-cuts a finished tree instead of rebuilding one.
- Clustering runs over distinct profiles weighted by how many cases each stands
  for, so a log's case count does not drive the size of the distance matrix.

Needed two additions to the host, both generic:

- a `keepCases` transformation operation — keep exactly this set of cases —
  which is how any analysis that has identified a set of cases can turn it into
  a log;
- `promenade.deriveLog(ops, { group, name })`, so a derivation that is not a
  repair gets its own derived log instead of accumulating into the shared one.
  Two clusters anded into one plan would keep no case at all.
