# Profiles, distances and the tree

Every choice this plugin offers is a choice the paper poses, and each one
changes what "these two cases are similar" means. This is what each does.

## 1. The profile

A trace becomes a vector of counts. Which counts is the perspective.

**What was done** — one dimension per activity, holding how many times the case
did it. Two cases doing the same work in a different order are identical here.

**In what order** — one dimension per directly-follows pair `a → b`. This is
what distinguishes a case from the same case run backwards. Only pairs the log
actually contains get a dimension, so the profile grows with the log's
behaviour rather than with the square of its alphabet.

**How long it took** — case duration, number of events, and the mean time
between events, each put on the log's own range.

**Who did it** — one dimension per resource.

### How the perspectives are balanced

Each **count** perspective is scaled to unit length on its own before the
perspectives are put together. Without that step the transition perspective —
hundreds of dimensions against the activity perspective's few dozen — simply
outvotes everything else, and switching a perspective on quietly changes what
the others mean. With it, "on" means "counts for as much as the others".

The **performance** perspective is scaled by a constant instead, because there
the magnitude *is* the information: a case that took a day and one that took a
minute have identical shapes and must not become the same point. Its three
features are already comparable, having each been put on the log's own range,
so the constant only sets how loudly the perspective speaks.

A feature at the bottom of its range keeps a small positive value rather than
zero. In a sparse vector zero means *absent*, and without that floor the
shortest case in the log would be indistinguishable from a case whose
timestamps are missing.

## 2. The distance

| Metric | What it compares | Use it when |
|---|---|---|
| **Euclidean** | how far apart the counts are | the default; the counts mean something |
| **Cosine** | the angle between the profiles | a long case and a short one doing the same work should be the same |
| **Jaccard** | the share of features not shared | only *whether* something happened matters |
| **Hamming** | how many features disagree | as Jaccard, but relative to the whole feature space |

Jaccard and Hamming read the profile as presence rather than counts, so the
scaling above does not apply to them.

Hamming's absolute value is small on a wide profile, being a share of *all*
features rather than of the ones in play. It orders pairs exactly as the count
of disagreements does, which is all any use of it here needs, but it is a
ranking rather than a percentage of anything a reader would recognise.

## 3. The tree

Every point starts as its own cluster and the two closest are joined, over and
over. Which two count as "closest" is the linkage:

| Linkage | The distance between two clusters | Tends to |
|---|---|---|
| **Ward** | the spread the merge would add | clusters of comparable size |
| **Average** | the mean over all member pairs | the usual compromise |
| **Complete** | the distance between the furthest members | compact clusters, outliers split off |
| **Single** | the distance between the nearest members | chain two groups together through one case between them |

Ward is not a distance but a cost, which is why its heights are on a different
scale from the other three, and why it is the one whose starting matrix has to
be built differently: for two points standing for `w₁` and `w₂` cases its
initial value is `sqrt(2·w₁·w₂/(w₁+w₂))` times their distance. Without that a
profile standing for a thousand identical cases would begin as close as one
standing for a single case.

The implementation is the nearest-neighbour chain algorithm (Müllner 2011),
which finds the same tree as the obvious closest-pair search in O(n²) instead
of O(n³). It is valid only for *reducible* linkages — those where merging two
clusters cannot bring the result closer to a third — which is true of all four
above and false of centroid and median linkage. Those are therefore not
offered, rather than offered and quietly wrong.

## 4. The cut

Applying the first `n − k` merges and stopping leaves `k` clusters. They are
numbered biggest first, so a cut at 5 and a cut at 6 still talk about roughly
the same "Cluster 1" and dragging the slider reads as a refinement rather than
a reshuffle.

### The silhouette

For each case: `a` is its mean distance to the rest of its own cluster, `b` the
mean distance to the nearest other cluster, and the silhouette is
`(b − a) / max(a, b)` — 1 when it is far closer to its own than to any other, 0
on the border, negative when it would be happier elsewhere (Rousseeuw 1987).

Scoring one cut costs a pass over the distance matrix, and scoring twenty of
them costs one pass in total rather than twenty, because the cuts are nested:
going from `k+1` clusters to `k` merges two of them, and each case's distance
to the merged cluster is the sum of its distances to the two halves. That is
why the curve is there at all, and every level of it is checked against the
silhouette computed from scratch in the invariants.

A cluster holding a single profile scores 0 rather than 1. It has no
within-cluster distance, and calling that a perfect fit would make "one cluster
per outlier" the best answer every time.

## 5. Scale

Cases with the same profile are one **point**, weighted by how many cases it
stands for, and every average, linkage step and silhouette here is weighted by
that. The result is therefore the clustering of the log, not of its variant
set — which is the usual thing to get wrong when clustering variants for speed.

The distance matrix is quadratic in the number of points: the default cap of
3000 points is 4.5 million distances and 18 MB of `f32`, and the maximum of
6000 is four times that. Above the cap the most common profiles
build the tree, and the rest join the cluster whose most central member they
are nearest to. That is an approximation, and the number of cases it affected
is reported rather than hidden.

`f32` costs some precision, and one place shows it: Ward's recurrence works in
squared distances, so its error comes back out under a square root — about
3e-4 on heights near zero. Distances themselves are exact to `f32`, because
the Euclidean distance is accumulated as a squared difference during the sparse
merge rather than recovered from `|a|² + |b|² − 2(a·b)`, which loses precision
exactly where it matters: between two nearly identical profiles.
