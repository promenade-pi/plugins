#!/bin/bash
# Mirrors plugins/log-skeleton-rs/package.sh: Rust tests, wasm-pack, the view
# bundles, then the archive.
#
# `cargo test --release` runs FIRST and the `set -e` is load-bearing. Clustering
# has no ground truth: a wrong linkage, a distance that loses precision where it
# matters, or a cut that is not a partition all produce a result that looks
# exactly like a correct one. The invariants — the chain algorithm against the
# definitions, the one-pass silhouette against the direct one, and every case in
# exactly one cluster — are what stands between that and a package.
set -euo pipefail
cd "$(dirname "$0")"

CLUSTER_CHECK_CASES="${CLUSTER_CHECK_CASES:-50000}" cargo test --release -p trace-clustering-core
wasm-pack build --target web --out-dir pkg --release
( cd view-src && npm install --no-audit --no-fund && npm run check && npm run build )

OUT="dist"
NAME="$(node -p "require('./manifest.json').id")-$(node -p "require('./manifest.json').version").pmplugin"
rm -rf "$OUT" && mkdir -p "$OUT/stage"

cp manifest.json README.md CHANGELOG.md "$OUT/stage/"
cp pkg/promenade_trace_clustering.js pkg/promenade_trace_clustering_bg.wasm "$OUT/stage/"
cp -R docs "$OUT/stage/"
cp -R view "$OUT/stage/"

( cd "$OUT/stage" && zip -q -r "../$NAME" . )
rm -rf "$OUT/stage"

echo "built $OUT/$NAME"
unzip -l "$OUT/$NAME"
