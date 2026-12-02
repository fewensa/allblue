#!/usr/bin/env bash
set -euo pipefail
promotable() {
  local metadata artifacts
  metadata=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$1") || return 1
  jq -e '.conclusion == "success" and .event == "workflow_dispatch" and .path == ".github/workflows/release.yml"' <<< "$metadata" >/dev/null || return 1
  local sha
  sha=$(jq -r '.head_sha' <<< "$metadata")
  git merge-base --is-ancestor "$sha" HEAD && python3 scripts/prepare-release.py --verify-promotion-diff "${sha}..HEAD" || return 1
  artifacts=$(gh api --paginate "repos/$GITHUB_REPOSITORY/actions/runs/$1/artifacts" --jq '.artifacts[] | select(.expired == false) | .name') || return 1
  for artifact in release-dist node-prebuilds npm-dryrun-dist; do
    grep -Fxq "$artifact" <<< "$artifacts" || return 1
  done
}
if [ -n "$INPUT_PROMOTE_RUN_ID" ]; then
  if ! [[ "$INPUT_PROMOTE_RUN_ID" =~ ^[0-9]+$ ]]; then
    echo "promote_run_id must be a numeric workflow run ID." >&2
    exit 1
  fi
  python3 scripts/prepare-release.py --check-populated --version "$VERSION"
  promotable "$INPUT_PROMOTE_RUN_ID"
  echo "promote_run_id=${INPUT_PROMOTE_RUN_ID}" >> "$GITHUB_OUTPUT"
  exit 0
fi
if [ "$DRY_RUN" = "true" ]; then
  echo "promote_run_id=" >> "$GITHUB_OUTPUT"
  exit 0
fi
python3 scripts/prepare-release.py --check-populated --version "$VERSION"
head_sha=$(git rev-parse HEAD)
parent_sha=$(git rev-parse HEAD~1 2>/dev/null || true)
found=""
runs=$(gh run list -R "$GITHUB_REPOSITORY" --workflow release.yml --status success --limit 20 --json databaseId,headSha --jq '.[] | "\(.databaseId)\t\(.headSha)"')
while IFS=$'\t' read -r run_id run_sha; do
  [ -n "$run_id" ] || continue
  if [ "$run_sha" != "$head_sha" ] && { [ -z "$parent_sha" ] || [ "$run_sha" != "$parent_sha" ]; }; then
    continue
  fi
  promotable "$run_id" || continue
  tmp=$(mktemp -d)
  if gh run download "$run_id" -R "$GITHUB_REPOSITORY" -n release-dist -D "$tmp" 2>/dev/null && [ -f "$tmp/manifest.json" ]; then
    src=$(python3 -c 'import json,sys; m=json.load(open(sys.argv[1])); print(m["commit_sha"] if m.get("schema_version")==1 and m.get("version")==sys.argv[2] else "")' "$tmp/manifest.json" "$VERSION")
    if [ -n "$src" ] \
      && python3 scripts/sync-sdk-hashes.py --manifest "$tmp/manifest.json" --check >/dev/null 2>&1 \
      && python3 scripts/prepare-release.py --verify-promotion-diff "${src}..HEAD" >/dev/null 2>&1; then
      found="$run_id"
      rm -rf "$tmp"
      break
    fi
  fi
  rm -rf "$tmp"
done <<< "$runs"
echo "promote_run_id=${found}" >> "$GITHUB_OUTPUT"
