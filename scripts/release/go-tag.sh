#!/usr/bin/env bash
set -euo pipefail
module=github.com/fewensa/allblue/go
[[ $(cd go && go list -m) == "$module" ]]
(cd go && go list ./... >/dev/null)
[[ $DRY_RUN != true ]] || exit 0
tag="refs/tags/go/v$VERSION"
remote=$(git ls-remote origin "$tag" "$tag^{}")
if [[ -z $remote ]]; then
  git push origin "$GITHUB_SHA:$tag"
else
  [[ $(awk 'END {print $1}' <<< "$remote") == "$GITHUB_SHA" ]]
fi
curl --retry 8 --retry-all-errors --retry-max-time 240 -fsS "https://proxy.golang.org/$module/@v/v$VERSION.info"
