#!/usr/bin/env bash
set -euo pipefail
if ! gh release view "$TAG" >/dev/null 2>&1; then
  source_url="${GITHUB_SERVER_URL:-https://github.com}/${GITHUB_REPOSITORY:-fewensa/allblue}/blob/$TAG"
  notes=$(cat <<EOF
[Transport support and device IDs]($source_url/README.md) · [Channel lifetimes, write results, and cancellation]($source_url/docs/ABI_AND_API_STABILITY.md) · [Apple permissions and Bonjour]($source_url/docs/APPLE_PLATFORM_REQUIREMENTS.md) · [Process network binding]($source_url/docs/PROCESS_NETWORK_BINDING.md) · [MiniApp host capabilities]($source_url/ts/packages/miniapp/README.md)
EOF
)
  gh release create "$TAG" --draft --verify-tag --title "$TAG" --generate-notes --notes "$notes"
fi
gh release upload "$TAG" dist/* --clobber
gh release edit "$TAG" --draft=false
