#!/usr/bin/env bash
set -euo pipefail
git clone --branch main git@github.com:fewensa/allblue-release.git swift-mirror
cd swift-mirror
# A repeated release must reproduce the tagged tree, even if main has advanced.
if git show-ref --verify --quiet "refs/tags/$VERSION"; then
  git checkout --detach "refs/tags/$VERSION"
fi
rsync -a --delete --exclude='/.git' --exclude='/.build' --exclude='/.swiftpm' --exclude='/maven/' ../swift-dist/ ./
git add -A
if git show-ref --verify --quiet "refs/tags/$VERSION"; then
  git diff --cached --exit-code
  exit 0
fi
if ! git diff --cached --quiet; then
  git -c user.name='github-actions[bot]' -c user.email='41898282+github-actions[bot]@users.noreply.github.com' commit -m "Release $VERSION"
fi
git tag "$VERSION"
git push --atomic origin main "refs/tags/$VERSION"
