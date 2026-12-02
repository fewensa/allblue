#!/usr/bin/env bash
set -euo pipefail
if ! gh release view "$TAG" >/dev/null 2>&1; then
  gh release create "$TAG" --draft --verify-tag --title "$TAG" --generate-notes
fi
gh release upload "$TAG" dist/* --clobber
gh release edit "$TAG" --draft=false
