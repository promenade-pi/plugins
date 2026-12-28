#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# The invariants gate the package: a differential against the paper's own
# implementation plus its theorems over randomised models. A failing check
# means the extraction has drifted from the construction it claims to be, and
# a package built anyway would be a wrong answer with a confident view on top.
echo "running invariants..."
python3 check/run.py

OUT="dist"
NAME="$(node -p "require('./manifest.json').id")-$(node -p "require('./manifest.json').version").pmplugin"
rm -rf "$OUT" && mkdir -p "$OUT/stage"
cp manifest.json plugin.py signature-view.js comparison-view.js README.md CHANGELOG.md "$OUT/stage/"
( cd "$OUT/stage" && zip -q -r "../$NAME" . )
rm -rf "$OUT/stage"
echo "built $OUT/$NAME"
unzip -l "$OUT/$NAME"
