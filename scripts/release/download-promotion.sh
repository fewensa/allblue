#!/usr/bin/env bash
set -euo pipefail
rm -rf dist
gh run download "$PROMOTE_RUN_ID" -R "$GITHUB_REPOSITORY" -n release-dist -D dist
gh run download "$PROMOTE_RUN_ID" -R "$GITHUB_REPOSITORY" -n node-prebuilds -D node-prebuilds
source_commit=$(python3 -c 'import json,sys; m=json.load(open("dist/manifest.json")); assert m["schema_version"]==1 and m["version"]==sys.argv[1] and sum(len(p["targets"]) for p in m["packages"].values())==19; print(m["commit_sha"])' "$VERSION")
python3 scripts/prepare-release.py --verify-promotion-diff "${source_commit}..HEAD"
python3 scripts/sync-sdk-hashes.py --manifest dist/manifest.json --check
(cd dist && sha256sum -c SHA256SUMS.txt)
