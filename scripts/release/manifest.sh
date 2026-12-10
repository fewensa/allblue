#!/usr/bin/env bash
set -euo pipefail
python3 scripts/gen-manifest.py \
  --version "$VERSION" \
  --commit "$COMMIT_SHA" \
  --dist-dir dist \
  --require-complete-matrix --require-splits --require-ohos
(cd dist && sha256sum -c SHA256SUMS.txt)
python3 scripts/release/inspect_packages.py dist "$VERSION"
