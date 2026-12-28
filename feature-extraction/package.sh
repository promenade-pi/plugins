#!/bin/bash
# Builds the .pmplugin package: the Python module, the view bundle, metadata.
#
# `check.mjs` runs first and the `set -e` is load-bearing. A feature table is
# handed to a model, and the failures that matter are the ones that still
# produce a table: a target that leaks, a split that is not deterministic, a
# column of zeros standing in for something the log never recorded. Those are
# what the checks are about.
set -euo pipefail
cd "$(dirname "$0")"

node check.mjs
( cd view-src && npm install --no-audit --no-fund && npm run check && npm run build )

OUT="dist"
NAME="$(node -p "require('./manifest.json').id")-$(node -p "require('./manifest.json').version").pmplugin"
rm -rf "$OUT" && mkdir -p "$OUT/stage"

cp manifest.json plugin.py README.md CHANGELOG.md "$OUT/stage/"
cp -R docs "$OUT/stage/"
cp -R view "$OUT/stage/"

( cd "$OUT/stage" && zip -q -r "../$NAME" . )
rm -rf "$OUT/stage"

echo "built $OUT/$NAME"
unzip -l "$OUT/$NAME"
