# Changelog

## 0.1.1

User-facing text switched to American spelling — "colour" to "color",
"behaviour" to "behavior", "visualisation" to "visualization" and the like.
The edits were made some time ago but never packaged, so the published copy
still carried the British forms. No behaviour change, and no code touched.

## 0.1.0 — 2026-08-18

Initial release. Discovers an `ObjectCentricPetriNet` via
`pm4py.discover_oc_petri_net`, run in Pyodide — the same artifact type
`run.promenade.ocpn` (Rust) produces, so either of the installed OCPN
viewers renders it. One action, `ObjectCentricEventLog` in directly, no
internal projection stage (pm4py handles every object type itself).
