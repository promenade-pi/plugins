# Changelog

## 0.1.11

Segments with the same duration now always get the same color. Ties used to
be split at random to make four equally large groups, so identical durations
could appear as both "fastest" and "slowest", differently on each load.

## 0.1.10

User-facing text switched to American spelling — "colour" to "color",
"behaviour" to "behavior", "visualisation" to "visualization" and the like.
The edits were made some time ago but never packaged, so the published copy
still carried the British forms. No behaviour change, and no code touched.

## 0.1.9

Changelog starts here; versions before 0.1.9 were not individually tracked.

Fine-grained performance analysis after Denisov, Fahland, and van der
Aalst: every observed directly-follows segment is plotted over calendar
time and coloured by its duration class, exposing batching, queuing,
slowdowns, and drift hidden by aggregated averages. On OCELs it can
consume source-bound Interaction Atlas lasso cohorts.
