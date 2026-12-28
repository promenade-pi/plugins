# Test oracle — not shipped

Seven unmodified modules from [`proc-posets`](https://github.com/AntonyRLee/proc-posets)
at commit `0942adb089d1b4dbaf740fdefc346e96c76c2ed1` (version 0.1.0), the
package Antony R. Lee released alongside *String Diagrams for Process Mining*.

They are here for one purpose: `../run.py` extracts a signature with this
plugin's own code and with these, over randomised models, and requires the two
to agree generator for generator. Drift from the published construction then
fails a build instead of reaching a comparison report.

Nothing in this directory is copied into the built `.pmplugin` — see
`../../package.sh`. `proc-posets` is MIT-licensed; its `LICENSE` is beside
this file and applies to every `.py` here. The modules are copied verbatim; to
refresh them, re-copy from the upstream repository at a recorded commit rather
than editing them in place, or the oracle stops being independent.

The four places where this plugin deliberately differs from the reference, and
which are therefore excluded from the differential and asserted separately,
are listed in `../../README.md`.
