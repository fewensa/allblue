#!/usr/bin/env bash
set -euo pipefail
python3 scripts/gen-manifest.py \
  --version "$VERSION" \
  --commit "$COMMIT_SHA" \
  --dist-dir dist \
  --require-complete-matrix
(cd dist && sha256sum -c SHA256SUMS.txt)
if [ "$DRY_RUN" != "true" ]; then
  python3 scripts/sync-sdk-hashes.py --manifest dist/manifest.json --check
fi
