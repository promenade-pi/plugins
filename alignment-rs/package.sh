#!/bin/bash
# Builds the .pmplugin package.
#
# A plugin package is a plain zip: manifest.json at the root, the wasm module
# and its glue beside it. Nothing host-specific and no build step on the
# installing side — the host reads the manifest, stores the files, and
# registers what the manifest declares.
set -euo pipefail
cd "$(dirname "$0")"

# The algorithms here are the whole plugin, and both are easy to break in
# ways nothing downstream would notice — a replay that quietly scores 1.0.
# `set -e` above makes this a gate: a failing test stops the package.
#
# `--workspace`, not a bare `cargo test`: the algorithms and their 23 tests
# live in `crates/alignment-core` since 0.4.0, and a bare run tests only the
# root package — which is now the wasm boundary and has no tests at all. A
# gate that runs zero tests passes every time.
cargo test --workspace --quiet

wasm-pack build --target web --out-dir pkg --release

OUT="dist"
NAME="$(node -p "require('./manifest.json').id")-$(node -p "require('./manifest.json').version").pmplugin"
rm -rf "$OUT" && mkdir -p "$OUT/stage"

cp manifest.json "$OUT/stage/"
cp pkg/promenade_alignment.js "$OUT/stage/"
cp pkg/promenade_alignment_bg.wasm "$OUT/stage/"
[ -f README.md ] && cp README.md "$OUT/stage/" || true
[ -f CHANGELOG.md ] && cp CHANGELOG.md "$OUT/stage/" || true
[ -d docs ] && cp -R docs "$OUT/stage/" || true

( cd "$OUT/stage" && zip -q -r "../$NAME" . )
rm -rf "$OUT/stage"

echo "built $OUT/$NAME"
unzip -l "$OUT/$NAME"
