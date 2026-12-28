#!/bin/bash
# Rust tests first, then wasm-pack, then the archive.
#
# `set -e` makes the tests a gate, and here that matters more than usual: a
# genetic algorithm always returns a model, and a model always looks
# plausible. The invariants are the only thing that can tell a search that
# works from one that is confidently optimising the wrong number — including
# the two that check against other plugins' crates entirely (every candidate
# is sound; a model that is the log scores one).
set -euo pipefail
cd "$(dirname "$0")"

ETM_CHECK_ROUNDS="${ETM_CHECK_ROUNDS:-600}" cargo test --release --workspace
wasm-pack build --target web --out-dir pkg --release

OUT="dist"
NAME="$(node -p "require('./manifest.json').id")-$(node -p "require('./manifest.json').version").pmplugin"
rm -rf "$OUT" && mkdir -p "$OUT/stage"

cp manifest.json README.md CHANGELOG.md "$OUT/stage/"
cp pkg/promenade_etm.js pkg/promenade_etm_bg.wasm "$OUT/stage/"
cp -R docs "$OUT/stage/"

( cd "$OUT/stage" && zip -q -r "../$NAME" . )
rm -rf "$OUT/stage"

echo "built $OUT/$NAME"
unzip -l "$OUT/$NAME"
